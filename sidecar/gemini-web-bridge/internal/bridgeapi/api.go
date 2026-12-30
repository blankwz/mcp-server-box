// Package bridgeapi provides a minimal loopback JSON API for mcp-server-box
// to manage Gemini Web accounts without bundling a third-party Web UI.
package bridgeapi

import (
	"net/http"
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
}

func Mount(router *gin.Engine, deps Deps) {
	g := router.Group("/api")
	g.GET("/accounts", func(c *gin.Context) {
		status := deps.Pool.Status()
		views := make([]accountView, len(status.Accounts))
		for i, acc := range status.Accounts {
			views[i].AccountStatus = acc
			if client := deps.Pool.Client(acc.AccountID); client != nil {
				views[i].Email = client.Email()
				views[i].Abuse = client.AbuseStatus()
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
		addr := strings.TrimSpace(req.Address)
		if addr == "" {
			addr = "127.0.0.1:9222"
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
}
