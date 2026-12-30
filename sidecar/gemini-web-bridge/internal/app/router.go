package app

import (
	"net/http"

	"github.com/gin-gonic/gin"

	"mcp-server-box/gemini-web-bridge/internal/adapter"
	"mcp-server-box/gemini-web-bridge/internal/balancer"
	"mcp-server-box/gemini-web-bridge/internal/bridgeapi"
	"mcp-server-box/gemini-web-bridge/internal/requestdb"
)

type Deps struct {
	Pool   *balancer.AccountPool
	Store  *requestdb.Store
	APIKey func() string
	Bridge *bridgeapi.Deps
}

var localProxies = []string{"127.0.0.1", "::1"}

// NewRouter mounts only the minimal OpenAI Chat/Models surface + loopback account API.
func NewRouter(deps Deps) *gin.Engine {
	pool := deps.Pool
	adapter.ConfigureStore(pool, deps.Store)
	gin.SetMode(gin.ReleaseMode)
	router := gin.New()
	_ = router.SetTrustedProxies(localProxies)
	router.Use(gin.Recovery(), securityHeaders)

	router.GET("/readyz", func(c *gin.Context) {
		status := pool.Status()
		body := gin.H{
			"status":    "ready",
			"engine":    "mcp-server-box/gemini-web-bridge",
			"accounts":  status.Total,
			"available": status.Available,
			"version":   Version(),
		}
		if !status.Ready() {
			body["status"] = "unavailable"
			c.JSON(http.StatusServiceUnavailable, body)
			return
		}
		c.JSON(http.StatusOK, body)
	})

	api := router.Group("")
	api.Use(adapter.CORSMiddleware())
	api.Use(adapter.DecompressMiddleware())
	api.Use(adapter.RequestMiddleware(deps.Store))
	api.Use(adapter.AuthMiddleware(deps.APIKey))
	api.Use(adapter.AccountMiddleware(pool))

	api.GET("/v1/models", adapter.ListModelsHandler(pool))
	api.GET("/v1/models/:model", adapter.RetrieveModelHandler(pool))
	api.POST("/v1/chat/completions", adapter.ChatCompletionHandler(pool))

	if deps.Bridge != nil {
		bridgeapi.Mount(router, *deps.Bridge)
	}

	router.NoRoute(func(c *gin.Context) {
		adapter.WriteOpenAINotFound(c)
	})
	return router
}

func securityHeaders(c *gin.Context) {
	header := c.Writer.Header()
	header.Set("X-Frame-Options", "DENY")
	header.Set("Content-Security-Policy", "frame-ancestors 'none'")
	header.Set("X-Content-Type-Options", "nosniff")
	header.Set("Referrer-Policy", "no-referrer")
	c.Next()
}
