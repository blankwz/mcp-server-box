package adapter

import (
	"context"
	"encoding/json"
	"fmt"
	"net/url"
	"slices"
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

// restrictAllowedTools honors OpenAI tool_choice.allowed_tools filtering and mode enforcement.
func restrictAllowedTools(bridge *ToolBridge, raw json.RawMessage) error {
	type reference struct {
		Type     string `json:"type"`
		Name     string `json:"name"`
		Function struct {
			Name string `json:"name"`
		} `json:"function"`
		Custom struct {
			Name string `json:"name"`
		} `json:"custom"`
	}
	var choice struct {
		Type         string      `json:"type"`
		Mode         string      `json:"mode"`
		Tools        []reference `json:"tools"`
		AllowedTools *struct {
			Mode  string      `json:"mode"`
			Tools []reference `json:"tools"`
		} `json:"allowed_tools"`
	}
	if json.Unmarshal(raw, &choice) != nil || choice.Type != "allowed_tools" {
		return nil
	}
	if choice.AllowedTools != nil {
		choice.Mode, choice.Tools = choice.AllowedTools.Mode, choice.AllowedTools.Tools
	}
	if choice.Mode != "auto" && choice.Mode != "required" {
		return fmt.Errorf("allowed_tools 的 mode 必须是 auto 或 required")
	}
	names := map[string]bool{}
	types := map[string]bool{}
	for _, tool := range choice.Tools {
		types[tool.Type] = true
		for _, name := range []string{tool.Name, tool.Function.Name, tool.Custom.Name} {
			if name != "" {
				names[name] = true
			}
		}
	}
	bridge.Definitions = slices.DeleteFunc(bridge.Definitions, func(definition ToolDefinition) bool {
		name := definition.Name
		if definition.Namespace != "" {
			name = definition.Namespace + "." + definition.Name
		}
		return !names[definition.Name] && !names[name]
	})
	bridge.CodeExecution = bridge.CodeExecution && types["code_interpreter"]
	bridge.WebSearch = bridge.WebSearch && (types["web_search"] || types["web_search_preview"] || types["web_search_2025_08_26"] || types["web_search_preview_2025_03_11"])
	bridge.ImageGeneration = bridge.ImageGeneration && types["image_generation"]
	bridge.Choice = choice.Mode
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
