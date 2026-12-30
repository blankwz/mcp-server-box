// Package requestdb provides lightweight JSON-backed persistence for sessions,
// cooldowns, pending temporary-chat cleanups, and model rename mappings without SQLite.
package requestdb

import (
	"context"
	"encoding/json"
	"os"
	"path/filepath"
	"sync"
	"time"

	"mcp-server-box/gemini-web-bridge/internal/gemini"
	"mcp-server-box/gemini-web-bridge/internal/logging"
)

const BodyLimit = 64 * 1024

type Body struct {
	Request           []byte
	RequestSize       int64
	RequestTruncated  bool
	Response          []byte
	ResponseSize      int64
	ResponseTruncated bool
}

type StoredSession struct {
	Key           string    `json:"key"`
	CID           string    `json:"cid"`
	RID           string    `json:"rid"`
	RCID          string    `json:"rcid"`
	Token         string    `json:"token"`
	ModelMode     int       `json:"model_mode"`
	Turns         int       `json:"turns"`
	Account       string    `json:"account"`
	ContextTokens int       `json:"context_tokens"`
	ExpiresAt     time.Time `json:"expires_at"`
}

type StoredCooldown struct {
	Account string    `json:"account"`
	Model   string    `json:"model"`
	Until   time.Time `json:"until"`
	Reason  string    `json:"reason"`
}

type PendingChat struct {
	CID     string `json:"cid"`
	Account string `json:"account"`
	Mode    int    `json:"mode"`
	Variant string `json:"variant"`
	Level   int    `json:"level"`
}

type UsageRecordQuery struct {
	From  time.Time
	To    time.Time
	Limit int
}

type UsageRecord struct {
	Model        string
	FirstEventMS int64
	State        string
}

type UsageRecordPage struct {
	Items []UsageRecord
}

type persistedState struct {
	Sessions     map[string]StoredSession         `json:"sessions,omitempty"`
	Cooldowns    []StoredCooldown                 `json:"cooldowns,omitempty"`
	PendingChats map[string]PendingChat           `json:"pending_chats,omitempty"`
	Renames      map[string]gemini.ModelRename    `json:"renames,omitempty"`
	Catalogs     map[string]gemini.AccountCatalog `json:"catalogs,omitempty"`
}

type Store struct {
	path  string
	mu    sync.Mutex
	state persistedState
}

func Open(path string) (*Store, error) {
	s := &Store{
		path: path,
		state: persistedState{
			Sessions:     map[string]StoredSession{},
			PendingChats: map[string]PendingChat{},
			Renames:      map[string]gemini.ModelRename{},
			Catalogs:     map[string]gemini.AccountCatalog{},
		},
	}
	if data, err := os.ReadFile(path); err == nil && len(data) > 0 {
		var loaded persistedState
		if err := json.Unmarshal(data, &loaded); err != nil {
			logging.Warn(logging.SourceService, "状态文件解析失败，将使用空状态启动", "路径", path, "错误", err)
		} else {
			if loaded.Sessions != nil {
				s.state.Sessions = loaded.Sessions
			}
			s.state.Cooldowns = loaded.Cooldowns
			if loaded.PendingChats != nil {
				s.state.PendingChats = loaded.PendingChats
			}
			if loaded.Renames != nil {
				s.state.Renames = loaded.Renames
			}
			if loaded.Catalogs != nil {
				s.state.Catalogs = loaded.Catalogs
			}
		}
	}
	return s, nil
}

func (s *Store) Close() error {
	if s == nil {
		return nil
	}
	s.mu.Lock()
	defer s.mu.Unlock()
	return s.flushLocked()
}

func (s *Store) flushLocked() error {
	if s.path == "" {
		return nil
	}
	if err := os.MkdirAll(filepath.Dir(s.path), 0o700); err != nil {
		return err
	}
	data, err := json.MarshalIndent(s.state, "", "  ")
	if err != nil {
		return err
	}
	tmp := s.path + ".tmp"
	if err := os.WriteFile(tmp, data, 0o600); err != nil {
		return err
	}
	return os.Rename(tmp, s.path)
}

func (s *Store) BodyCapture() bool { return false }

func (s *Store) Record(_ logging.RequestInfo, _ *Body) {}

func (s *Store) Records(_ context.Context, _ UsageRecordQuery) (UsageRecordPage, error) {
	return UsageRecordPage{}, nil
}

func (s *Store) SaveSessions(sessions []StoredSession) {
	if s == nil || len(sessions) == 0 {
		return
	}
	s.mu.Lock()
	defer s.mu.Unlock()
	for _, sess := range sessions {
		s.state.Sessions[sess.Key] = sess
	}
	_ = s.flushLocked()
}

func (s *Store) Sessions(_ context.Context, now time.Time) ([]StoredSession, error) {
	if s == nil {
		return nil, nil
	}
	s.mu.Lock()
	defer s.mu.Unlock()
	out := make([]StoredSession, 0, len(s.state.Sessions))
	for k, v := range s.state.Sessions {
		if !v.ExpiresAt.IsZero() && v.ExpiresAt.Before(now) {
			delete(s.state.Sessions, k)
			continue
		}
		out = append(out, v)
	}
	return out, nil
}

func (s *Store) PruneSessions(_ context.Context, now time.Time) error {
	if s == nil {
		return nil
	}
	s.mu.Lock()
	defer s.mu.Unlock()
	changed := false
	for k, v := range s.state.Sessions {
		if !v.ExpiresAt.IsZero() && v.ExpiresAt.Before(now) {
			delete(s.state.Sessions, k)
			changed = true
		}
	}
	if changed {
		return s.flushLocked()
	}
	return nil
}

func (s *Store) SaveCooldowns(_ context.Context, cooldowns []StoredCooldown) error {
	if s == nil {
		return nil
	}
	s.mu.Lock()
	defer s.mu.Unlock()
	s.state.Cooldowns = append([]StoredCooldown(nil), cooldowns...)
	return s.flushLocked()
}

func (s *Store) Cooldowns(_ context.Context, now time.Time) ([]StoredCooldown, error) {
	if s == nil {
		return nil, nil
	}
	s.mu.Lock()
	defer s.mu.Unlock()
	kept := make([]StoredCooldown, 0, len(s.state.Cooldowns))
	for _, c := range s.state.Cooldowns {
		if !c.Until.Before(now) {
			kept = append(kept, c)
		}
	}
	s.state.Cooldowns = kept
	return append([]StoredCooldown(nil), kept...), nil
}

func (s *Store) SavePendingChat(_ context.Context, chat PendingChat) error {
	if s == nil {
		return nil
	}
	s.mu.Lock()
	defer s.mu.Unlock()
	s.state.PendingChats[chat.CID] = chat
	return s.flushLocked()
}

func (s *Store) RemovePendingChat(_ context.Context, cid string) error {
	if s == nil {
		return nil
	}
	s.mu.Lock()
	defer s.mu.Unlock()
	delete(s.state.PendingChats, cid)
	return s.flushLocked()
}

func (s *Store) PendingChats(_ context.Context) ([]PendingChat, error) {
	if s == nil {
		return nil, nil
	}
	s.mu.Lock()
	defer s.mu.Unlock()
	out := make([]PendingChat, 0, len(s.state.PendingChats))
	for _, c := range s.state.PendingChats {
		out = append(out, c)
	}
	return out, nil
}

func (s *Store) LoadModelNames() (map[string]gemini.ModelRename, map[string]gemini.AccountCatalog, error) {
	if s == nil {
		return map[string]gemini.ModelRename{}, map[string]gemini.AccountCatalog{}, nil
	}
	s.mu.Lock()
	defer s.mu.Unlock()
	renames := make(map[string]gemini.ModelRename, len(s.state.Renames))
	for k, v := range s.state.Renames {
		renames[k] = v
	}
	catalogs := make(map[string]gemini.AccountCatalog, len(s.state.Catalogs))
	for k, v := range s.state.Catalogs {
		catalogs[k] = v
	}
	return renames, catalogs, nil
}

func (s *Store) SaveModelNames(accountID string, catalog gemini.AccountCatalog, renames map[string]gemini.ModelRename) error {
	if s == nil {
		return nil
	}
	s.mu.Lock()
	defer s.mu.Unlock()
	s.state.Catalogs[accountID] = catalog
	for k, v := range renames {
		s.state.Renames[k] = v
	}
	return s.flushLocked()
}
