package bridgeapi

import (
	"net/http"
	"net/http/httptest"
	"testing"

	"github.com/gin-gonic/gin"
)

func TestValidateLoopbackCDPAddress(t *testing.T) {
	okCases := []string{"", "127.0.0.1:9222", "localhost:9222", "http://127.0.0.1:9222", "[::1]:9222"}
	for _, raw := range okCases {
		if _, err := validateLoopbackCDPAddress(raw); err != nil {
			t.Fatalf("expected %q to be valid, got err=%v", raw, err)
		}
	}
	badCases := []string{"192.168.1.10:9222", "169.254.169.254:80", "example.com:9222", "127.0.0.1", "http://10.0.0.1:9222"}
	for _, raw := range badCases {
		if _, err := validateLoopbackCDPAddress(raw); err == nil {
			t.Fatalf("expected %q to be rejected", raw)
		}
	}
}

func TestLoopbackAndCSRFGuard(t *testing.T) {
	gin.SetMode(gin.TestMode)
	r := gin.New()
	r.GET("/api/ping", loopbackAndCSRFGuard(), func(c *gin.Context) {
		c.String(http.StatusOK, "ok")
	})

	// 1. Clean loopback request passes
	req := httptest.NewRequest(http.MethodGet, "/api/ping", nil)
	req.RemoteAddr = "127.0.0.1:54321"
	rec := httptest.NewRecorder()
	r.ServeHTTP(rec, req)
	if rec.Code != http.StatusOK {
		t.Fatalf("expected 200 for clean loopback, got %d", rec.Code)
	}

	// 2. Non-loopback IP rejected
	req2 := httptest.NewRequest(http.MethodGet, "/api/ping", nil)
	req2.RemoteAddr = "192.168.1.50:54321"
	rec2 := httptest.NewRecorder()
	r.ServeHTTP(rec2, req2)
	if rec2.Code != http.StatusForbidden {
		t.Fatalf("expected 403 for non-loopback IP, got %d", rec2.Code)
	}

	// 3. Browser Origin header rejected (CSRF guard)
	req3 := httptest.NewRequest(http.MethodGet, "/api/ping", nil)
	req3.RemoteAddr = "127.0.0.1:54321"
	req3.Header.Set("Origin", "https://evil.example")
	rec3 := httptest.NewRecorder()
	r.ServeHTTP(rec3, req3)
	if rec3.Code != http.StatusForbidden {
		t.Fatalf("expected 403 for browser Origin header, got %d", rec3.Code)
	}
}
