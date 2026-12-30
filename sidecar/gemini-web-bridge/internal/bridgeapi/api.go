// Package bridgeapi provides a minimal loopback JSON API for mcp-server-box
// to manage Gemini Web accounts without bundling a third-party Web UI.
package bridgeapi

import (
	"errors"
	"fmt"
	"net"
	"net/http"
	"net/url"
	"strings"

	"github.com/gin-gonic/gin"

	"mcp-server-box/gemini-web-bridge/internal/accounts"
	"mcp-server-box/gemini-web-bridge/internal/balancer"
	"mcp-server-box/gemini-web-bridge/internal/chromeauth"
	"mcp-server-box/gemini-web-bridge/internal/gemini"
)

type Deps struct {
	Pool     *balancer.AccountPool
	Accounts *accounts.Manager
	Version  string
}

type accountView struct {
	balancer.AccountStatus
	Email string              `json:"email,omitempty"`
	Abuse *gemini.AbuseStatus `json:"abuse,omitempty"`
	Usage *gemini.UsageInfo   `json:"usage,omitempty"`
}

func loopbackAndCSRFGuard() gin.HandlerFunc {
	return func(c *gin.Context) {
		host, _, err := net.SplitHostPort(c.Request.RemoteAddr)
		if err != nil {
			host = c.Request.RemoteAddr
		}
		ip := net.ParseIP(strings.Trim(host, "[]"))
		if ip == nil || !ip.IsLoopback() {
			c.AbortWithStatusJSON(http.StatusForbidden, gin.H{"error": "仅允许本机环回访问管理接口"})
			return
		}
		if origin := strings.TrimSpace(c.GetHeader("Origin")); origin != "" {
			c.AbortWithStatusJSON(http.StatusForbidden, gin.H{"error": "拒绝跨站浏览器请求"})
			return
		}
		c.Next()
	}
}

func validateLoopbackCDPAddress(raw string) (string, error) {
	trimmed := strings.TrimSpace(raw)
	if trimmed == "" {
		return "127.0.0.1:9222", nil
	}
	probe := trimmed
	if !strings.Contains(probe, "://") {
		probe = "http://" + probe
	}
	parsed, err := url.Parse(probe)
	if err != nil || parsed.Host == "" {
		return "", fmt.Errorf("无效的 CDP 地址: %q", trimmed)
	}
	h := strings.ToLower(parsed.Hostname())
	if h != "127.0.0.1" && h != "localhost" && h != "::1" {
		return "", fmt.Errorf("出于安全限制，CDP 地址仅允许本机环回（127.0.0.1 / localhost / ::1）")
	}
	if parsed.Port() == "" {
		return "", fmt.Errorf("CDP 地址必须包含端口号（如 127.0.0.1:9222）")
	}
	return trimmed, nil
}

func Mount(router *gin.Engine, deps Deps) {
	g := router.Group("/api", loopbackAndCSRFGuard())
	g.GET("/accounts", func(c *gin.Context) {
		status := deps.Pool.Status()
		views := make([]accountView, len(status.Accounts))
		for i, acc := range status.Accounts {
			views[i].AccountStatus = acc
			if client := deps.Pool.Client(acc.AccountID); client != nil {
				views[i].Email = client.Email()
				views[i].Abuse = client.AbuseStatus()
				views[i].Usage = client.CachedUsage()
			}
		}
		c.JSON(http.StatusOK, gin.H{
			"version":   deps.Version,
			"total":     status.Total,
			"available": status.Available,
			"accounts":  views,
		})
	})

	g.GET("/accounts/chrome", func(c *gin.Context) {
		if !chromeauth.Supported {
			c.JSON(http.StatusOK, gin.H{"supported": false, "profiles": []any{}})
			return
		}
		profiles, err := deps.Accounts.ChromeAccounts()
		if err != nil {
			c.JSON(http.StatusInternalServerError, gin.H{"error": err.Error()})
			return
		}
		c.JSON(http.StatusOK, gin.H{"supported": true, "profiles": profiles})
	})

	g.POST("/accounts/import/chrome", func(c *gin.Context) {
		if !chromeauth.Supported {
			c.JSON(http.StatusBadRequest, gin.H{"error": "当前系统不支持直接读取本机 Chrome Profile"})
			return
		}
		var req struct {
			Emails []string `json:"emails"`
			Proxy  string   `json:"proxy"`
		}
		if err := c.ShouldBindJSON(&req); err != nil {
			c.JSON(http.StatusBadRequest, gin.H{"error": "无效的请求体: " + err.Error()})
			return
		}
		importer := deps.Accounts.ChromeImporter(strings.TrimSpace(req.Proxy))
		targets := req.Emails
		if len(targets) == 0 {
			discovered, err := deps.Accounts.ChromeAccounts()
			if err != nil {
				c.JSON(http.StatusInternalServerError, gin.H{"error": err.Error()})
				return
			}
			for _, p := range discovered {
				if p.Importable && strings.TrimSpace(p.Email) != "" {
					targets = append(targets, p.Email)
				}
			}
		}
		if len(targets) == 0 {
			c.JSON(http.StatusBadRequest, gin.H{"error": "本机 Chrome 中未发现可导入的 Google 账号"})
			return
		}
		imported := []string{}
		errs := []string{}
		for _, email := range targets {
			email = strings.TrimSpace(email)
			if email == "" {
				continue
			}
			if err := importer(c.Request.Context(), email); err != nil {
				errs = append(errs, email+": "+err.Error())
			} else {
				imported = append(imported, email)
			}
		}
		c.JSON(http.StatusOK, gin.H{
			"ok":       len(imported) > 0,
			"imported": imported,
			"errors":   errs,
		})
	})

	g.POST("/accounts/import/cookie", func(c *gin.Context) {
		var req struct {
			Cookies  string `json:"cookies"`
			ID       string `json:"id"`
			Proxy    string `json:"proxy"`
			AuthUser int    `json:"auth_user"`
		}
		if err := c.ShouldBindJSON(&req); err != nil {
			c.JSON(http.StatusBadRequest, gin.H{"error": "无效的请求体: " + err.Error()})
			return
		}
		raw := strings.TrimSpace(req.Cookies)
		if raw == "" {
			c.JSON(http.StatusBadRequest, gin.H{"error": "cookies 不能为空"})
			return
		}
		id, err := deps.Accounts.ImportCookie(c.Request.Context(), raw, strings.TrimSpace(req.ID), strings.TrimSpace(req.Proxy), req.AuthUser)
		if err != nil {
			c.JSON(http.StatusBadRequest, gin.H{"error": err.Error()})
			return
		}
		c.JSON(http.StatusOK, gin.H{"ok": true, "id": id})
	})

	g.POST("/accounts/import/cdp", func(c *gin.Context) {
		var req struct {
			Address string `json:"address"`
			Proxy   string `json:"proxy"`
		}
		if err := c.ShouldBindJSON(&req); err != nil {
			c.JSON(http.StatusBadRequest, gin.H{"error": "无效的请求体: " + err.Error()})
			return
		}
		addr, err := validateLoopbackCDPAddress(req.Address)
		if err != nil {
			c.JSON(http.StatusBadRequest, gin.H{"error": err.Error()})
			return
		}
		discovery, err := deps.Accounts.DiscoverBrowser(c.Request.Context(), addr, strings.TrimSpace(req.Proxy))
		if err != nil {
			c.JSON(http.StatusBadRequest, gin.H{"error": err.Error()})
			return
		}
		imported := []string{}
		errs := []string{}
		for _, acc := range discovery.Accounts {
			id, err := deps.Accounts.ImportCookie(c.Request.Context(), discovery.Cookies, "", strings.TrimSpace(req.Proxy), acc.AuthUser)
			if err != nil {
				errs = append(errs, err.Error())
			} else {
				imported = append(imported, id)
			}
		}
		if len(discovery.Accounts) == 0 {
			id, err := deps.Accounts.ImportCookie(c.Request.Context(), discovery.Cookies, "", strings.TrimSpace(req.Proxy), 0)
			if err != nil {
				errs = append(errs, err.Error())
			} else {
				imported = append(imported, id)
			}
		}
		c.JSON(http.StatusOK, gin.H{
			"ok":       len(imported) > 0,
			"imported": imported,
			"errors":   errs,
		})
	})

	g.DELETE("/accounts/:id", func(c *gin.Context) {
		id := c.Param("id")
		if err := deps.Accounts.Remove(id); err != nil {
			c.JSON(http.StatusBadRequest, gin.H{"error": err.Error()})
			return
		}
		c.JSON(http.StatusOK, gin.H{"ok": true, "id": id})
	})

	g.POST("/accounts/:id/verify", func(c *gin.Context) {
		id := c.Param("id")
		deps.Pool.ClearCooldown(id, "")
		if err := deps.Accounts.Verify(id); err != nil {
			c.JSON(http.StatusBadRequest, gin.H{"error": err.Error()})
			return
		}
		c.JSON(http.StatusOK, gin.H{"ok": true, "id": id})
	})

	g.POST("/accounts/:id/usage", func(c *gin.Context) {
		id := c.Param("id")
		client := deps.Pool.Client(id)
		if client == nil {
			c.JSON(http.StatusConflict, gin.H{"error": "账号未就绪或不存在"})
			return
		}
		usage, err := client.FetchUsage(c.Request.Context())
		if err != nil {
			if errors.Is(err, gemini.ErrUsageUnavailable) {
				c.JSON(http.StatusOK, gin.H{"ok": true, "id": id, "usage": nil, "note": err.Error()})
				return
			}
			c.JSON(http.StatusBadGateway, gin.H{"error": err.Error()})
			return
		}
		c.JSON(http.StatusOK, gin.H{"ok": true, "id": id, "usage": usage})
	})

	g.POST("/accounts/:id/toggle", func(c *gin.Context) {
		id := c.Param("id")
		var req struct {
			Enabled bool `json:"enabled"`
		}
		if err := c.ShouldBindJSON(&req); err != nil {
			c.JSON(http.StatusBadRequest, gin.H{"error": "无效的请求体: " + err.Error()})
			return
		}
		if err := deps.Accounts.SetEnabled(id, req.Enabled); err != nil {
			c.JSON(http.StatusBadRequest, gin.H{"error": err.Error()})
			return
		}
		c.JSON(http.StatusOK, gin.H{"ok": true, "id": id, "enabled": req.Enabled})
	})

	g.GET("/gems", func(c *gin.Context) {
		type gemItem struct {
			ID          string `json:"id"`
			DisplayName string `json:"display_name"`
			GemID       string `json:"gem_id,omitempty"`
			Kind        string `json:"kind"` // "gem" | "deep_research"
			Predefined  bool   `json:"predefined,omitempty"`
			AccountID   string `json:"account_id"`
		}
		seen := map[string]bool{}
		items := []gemItem{}
		for _, acc := range deps.Pool.Status().Accounts {
			client := deps.Pool.Client(acc.AccountID)
			if client == nil {
				continue
			}
			for _, m := range client.Models() {
				kind := ""
				if m.Gem != "" {
					kind = "gem"
				} else if m.Feature == gemini.FeatureDeepResearch {
					kind = "deep_research"
				} else {
					continue
				}
				if seen[m.ID] {
					continue
				}
				seen[m.ID] = true
				items = append(items, gemItem{
					ID:          m.ID,
					DisplayName: m.DisplayName,
					GemID:       m.Gem,
					Kind:        kind,
					Predefined:  m.PredefinedGem,
					AccountID:   acc.AccountID,
				})
			}
		}
		c.JSON(http.StatusOK, gin.H{"items": items})
	})

	g.DELETE("/conversations/:cid", func(c *gin.Context) {
		cid := strings.TrimSpace(c.Param("cid"))
		accountID := strings.TrimSpace(c.Query("account_id"))
		if cid == "" {
			c.JSON(http.StatusBadRequest, gin.H{"error": "cid 不能为空"})
			return
		}
		var client *gemini.Client
		if accountID != "" {
			client = deps.Pool.Client(accountID)
		} else {
			for _, acc := range deps.Pool.Status().Accounts {
				if cl := deps.Pool.Client(acc.AccountID); cl != nil {
					client = cl
					break
				}
			}
		}
		if client == nil {
			c.JSON(http.StatusConflict, gin.H{"error": "没有就绪的账号可执行删除会话"})
			return
		}
		if err := client.DeleteConversation(c.Request.Context(), cid, 0, "", 0); err != nil {
			c.JSON(http.StatusBadGateway, gin.H{"error": err.Error()})
			return
		}
		c.JSON(http.StatusOK, gin.H{"ok": true, "cid": cid})
	})
}
