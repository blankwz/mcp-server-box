package adapter

import (
	"context"
	"encoding/json"
	"net/url"
	"strings"

	"mcp-server-box/gemini-web-bridge/internal/gemini"
)

const fileUploadLimit = 50 << 20

func splitDataURL(raw string) (mimeType string, data string, ok bool) {
	if !strings.HasPrefix(raw, "data:") {
		return "", "", false
	}
	rest := strings.TrimPrefix(raw, "data:")
	meta, payload, found := strings.Cut(rest, ",")
	if !found {
		return "", "", false
	}
	mime := strings.TrimSuffix(strings.TrimSpace(meta), ";base64")
	return strings.TrimSpace(mime), strings.TrimSpace(payload), true
}

func mediaTokens(_ []gemini.FileData) int {
	return 0
}

func restrictAllowedTools(_ *ToolBridge, _ json.RawMessage) error {
	return nil
}

func customToolInput(raw json.RawMessage) string {
	var parsed struct {
		Input string `json:"input"`
	}
	if json.Unmarshal(raw, &parsed) == nil && parsed.Input != "" {
		return parsed.Input
	}
	return string(raw)
}

func mimeTypeToExt(mimeType string) string {
	switch strings.ToLower(strings.TrimSpace(mimeType)) {
	case "image/png":
		return ".png"
	case "image/jpeg", "image/jpg":
		return ".jpg"
	case "image/webp":
		return ".webp"
	case "image/gif":
		return ".gif"
	case "application/pdf":
		return ".pdf"
	case "text/plain":
		return ".txt"
	case "application/json":
		return ".json"
	default:
		return ".bin"
	}
}

func referencedFile(_ context.Context, _ map[string]json.RawMessage) (*gemini.FileData, bool, error) {
	return nil, false, nil
}

func isYouTubeURL(raw string) bool {
	u, err := url.Parse(strings.TrimSpace(raw))
	if err != nil {
		return false
	}
	host := strings.ToLower(u.Hostname())
	return host == "youtu.be" || host == "youtube.com" || strings.HasSuffix(host, ".youtube.com")
}

func beginLocalMCPRequest(_ string) string                       { return "" }
func localMCPToolCalled(_ string) bool                           { return false }
func finishLocalMCPRequest(_ string) ([]gemini.MCPToolCall, bool) { return nil, false }
