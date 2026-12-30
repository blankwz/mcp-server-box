// Package app boots the stripped-down headless Gemini Web reverse-control bridge.
package app

import (
	"cmp"
	"context"
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"io"
	"net"
	"net/http"
	"os"
	"os/signal"
	"path/filepath"
	"runtime"
	"slices"
	"strconv"
	"strings"
	"syscall"
	"time"

	"github.com/gofrs/flock"
	"github.com/joho/godotenv"
	"golang.org/x/term"

	"mcp-server-box/gemini-web-bridge/internal/accounts"
	"mcp-server-box/gemini-web-bridge/internal/adapter"
	"mcp-server-box/gemini-web-bridge/internal/auth"
	"mcp-server-box/gemini-web-bridge/internal/balancer"
	"mcp-server-box/gemini-web-bridge/internal/bridgeapi"
	"mcp-server-box/gemini-web-bridge/internal/chromeauth"
	"mcp-server-box/gemini-web-bridge/internal/config"
	"mcp-server-box/gemini-web-bridge/internal/gemini"
	"mcp-server-box/gemini-web-bridge/internal/logging"
	"mcp-server-box/gemini-web-bridge/internal/proxypool"
	"mcp-server-box/gemini-web-bridge/internal/requestdb"
)

const (
	shutdownGrace = 10 * time.Second
	dataDir       = "data"
)

var (
	version        = "0.1.0-mcpbox"
	lockPath       = filepath.Join(dataDir, "gemini-web-bridge.lock")
	servedAuthPath = filepath.Join(dataDir, "served-auth.json")
	logFilePath    = filepath.Join(dataDir, "logs", "gemini-web-bridge.log")
)

func Version() string {
	return version
}

func Main(args []string) error {
	loadDotenv()
	if len(args) != 0 {
		switch args[0] {
		case "setup":
			ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
			defer stop()
			return chromeauth.RunSetup(ctx, args[1:], os.Stdin, os.Stdout, os.Stderr, term.IsTerminal(int(os.Stdin.Fd())), servedAuthPaths())
		case "version", "--version", "-version":
			fmt.Println("gemini-web-bridge " + Version())
			return nil
		}
	}
	cfg, err := loadConfig(args)
	if err != nil {
		return err
	}
	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer stop()
	return runServer(ctx, cfg)
}

func servedAuthPaths() []string {
	lock := flock.New(lockPath)
	if locked, err := lock.TryLock(); err != nil || locked {
		_ = lock.Unlock()
		return nil
	}
	var paths []string
	data, _ := os.ReadFile(servedAuthPath)
	_ = json.Unmarshal(data, &paths)
	return paths
}

func loadDotenv() {
	values, err := godotenv.Read()
	if err != nil {
		return
	}
	for k, v := range values {
		if _, ok := os.LookupEnv(k); !ok {
			_ = os.Setenv(k, v)
		}
	}
}

func loadConfig(args []string) (config.Config, error) {
	cfg := config.Load()
	cfg.Locked = map[string]string{}
	flags := flag.NewFlagSet("gemini-web-bridge", flag.ContinueOnError)
	flags.SetOutput(io.Discard)
	authDefault := strings.Join(cfg.AuthStatePaths, ",")
	if authDefault == "" {
		authDefault = "auth"
	}
	authPaths := flags.String("auth", authDefault, "认证文件、目录或逗号分隔的多个路径")
	listenAddr := flags.String("listen", cfg.ListenAddress, "服务监听地址（仅建议本机环回）")
	taskThinking := flags.Bool("task-thinking", cfg.TaskThinking, "在 -task 模型上允许显式指定的思考强度")
	if err := flags.Parse(args); errors.Is(err, flag.ErrHelp) {
		fmt.Fprintln(os.Stderr, "Usage: gemini-web-bridge [--listen 127.0.0.1:18007] [--auth auth] | setup [--cdp 127.0.0.1:9222] | version")
		return config.Config{}, err
	} else if err != nil {
		return config.Config{}, err
	}
	cfg.AuthStatePaths = config.SplitList(*authPaths)
	cfg.ListenAddress = strings.TrimSpace(*listenAddr)
	cfg.TaskThinking = *taskThinking
	if cfg.ListenAddress == "" {
		return config.Config{}, fmt.Errorf("监听地址不能为空")
	}
	if !adapter.LoopbackHost(cfg.ListenAddress) && !strings.EqualFold(strings.TrimSpace(os.Getenv("ALLOW_NON_LOOPBACK")), "true") {
		return config.Config{}, fmt.Errorf("出于安全边界限制，gemini-web-bridge 默认仅允许监听本机环回地址（%s）；如需覆盖请显式设置 ALLOW_NON_LOOPBACK=true", cfg.ListenAddress)
	}
	return cfg, nil
}

func runServer(ctx context.Context, cfg config.Config) error {
	started := time.Now()
	logging.Setup(logging.Options{Level: cfg.LogLevel, Format: cfg.LogFormat, Writer: os.Stderr})
	if err := os.MkdirAll(dataDir, 0o700); err != nil {
		return fmt.Errorf("创建数据目录: %w", err)
	}
	_ = logging.SetFile(logFilePath, cfg.LogFile, cfg.LogMaxTotalMB)

	lock := flock.New(lockPath)
	locked, err := lock.TryLock()
	if err != nil {
		return fmt.Errorf("获取实例锁: %w", err)
	}
	if !locked {
		return fmt.Errorf("同一目录已有 gemini-web-bridge 实例在运行（%s）", lockPath)
	}
	defer lock.Unlock()

	served, _ := json.Marshal(append(slices.Clone(cfg.AuthStatePaths), authDir(cfg.AuthStatePaths)))
	_ = os.WriteFile(servedAuthPath, served, 0o600)

	listener, err := net.Listen("tcp", cfg.ListenAddress)
	if err != nil {
		return fmt.Errorf("监听 %s 失败: %w", cfg.ListenAddress, err)
	}
	defer listener.Close()

	go logging.Watch(ctx)

	store, err := requestdb.Open(filepath.Join(dataDir, "bridge-state.json"))
	if err != nil {
		return fmt.Errorf("打开状态库: %w", err)
	}
	defer store.Close()
	if err := gemini.LoadModelNames(store); err != nil {
		return fmt.Errorf("读取模型改名记录: %w", err)
	}

	authDirectory := authDir(cfg.AuthStatePaths)
	if err := os.MkdirAll(authDirectory, 0o700); err != nil {
		return fmt.Errorf("创建认证目录: %w", err)
	}
	loaded, err := auth.LoadFiles(cfg.AuthStatePaths)
	if err != nil {
		return err
	}
	ids := make([]string, 0, len(loaded))
	for _, a := range loaded {
		ids = append(ids, a.ID)
	}
	logging.SetSourceWidth(ids)

	adapter.ConfigureSessionTTL(cfg.SessionTTL)
	pool := balancer.NewAccountPool(cfg.AccountCooldown, cfg.SessionTTL)
	manager := accounts.New(ctx, pool, accounts.Settings{
		InitTimeout:   cfg.InitTimeout,
		RetryInterval: cfg.AccountCooldown,
		Proxy:         cfg.ProxyURL,
		SaveHistory:   cfg.SaveHistory,
		AuthDir:       authDirectory,
		Concurrency:   cfg.PerAccountConcurrency,
	})
	pool.SetStrategy(cfg.RoutingStrategy)
	pool.SetAPIKeyAccounts(cfg.APIKeyAccounts)
	pool.SetAccountOrder(cfg.AccountOrder)
	pool.SetModelAccounts(cfg.ModelAccounts)
	adapter.SetFirstEventHedge(firstEventHedge(cfg))
	adapter.SetFirstEventTimeout(config.ParseOptionalSeconds(cfg.FirstEventTimeout))
	adapter.SetAccountSwitches(cfg.MaxAccountSwitches)
	adapter.SetQuotaSwitches(config.ParseQuotaSwitches(cfg.MaxQuotaSwitches))
	adapter.SetAccountSwitchInterval(config.ParseOptionalSeconds(cfg.AccountSwitchInterval))
	adapter.SetResponseModes(cfg.NonstreamKeepalive, cfg.FakeStream)
	adapter.SetContinueSession(cfg.ContinueSession)
	adapter.SetTaskThinking(cfg.TaskThinking)

	server := &http.Server{
		ReadHeaderTimeout: 10 * time.Second,
		Handler: NewRouter(Deps{
			Pool:   pool,
			Store:  store,
			APIKey: func() string { return cfg.ProxyAPIKey },
			Bridge: &bridgeapi.Deps{
				Pool:     pool,
				Accounts: manager,
				Version:  Version(),
			},
		}),
	}

	serveErr := make(chan error, 1)
	go func() { serveErr <- server.Serve(listener) }()

	cleanupCtx, stopCleanup := context.WithCancel(ctx)
	defer stopCleanup()
	go adapter.CleanupTemporaryChats(cleanupCtx, pool)

	proxy := cmp.Or(proxypool.Redact(cfg.ProxyURL), proxypool.Redact(proxypool.System()), "无")
	logging.Info(logging.SourceService, "gemini-web-bridge 启动",
		"版本", Version(), "Go", strings.TrimPrefix(runtime.Version(), "go"),
		"监听", listener.Addr().String(), "账号", len(loaded), "代理", proxy)

	manager.Start(loaded)
	status := pool.Status()
	logging.Info(logging.SourceService, "账号初始化完成",
		"就绪", status.Available, "总账号", status.Total, "模型", len(pool.ModelAccounts()), "耗时", time.Since(started))

	select {
	case err := <-serveErr:
		if !errors.Is(err, http.ErrServerClosed) {
			return err
		}
		return nil
	case <-ctx.Done():
	}

	shutdownCtx, cancel := context.WithTimeout(context.Background(), shutdownGrace)
	defer cancel()
	if err := server.Shutdown(shutdownCtx); err != nil {
		_ = server.Close()
	}
	adapter.DeleteTemporaryChats(shutdownCtx, pool)
	return nil
}

func authDir(paths []string) string {
	for _, p := range paths {
		if info, err := os.Stat(p); err == nil && info.IsDir() {
			if _, err := os.Stat(filepath.Join(p, "storage-state.json")); err != nil {
				return p
			}
		}
	}
	return "auth"
}

func firstEventHedge(cfg config.Config) adapter.FirstEventHedge {
	seconds, _ := strconv.Atoi(cfg.FirstEventHedge)
	return adapter.FirstEventHedge{
		Auto:   cfg.FirstEventHedge == "auto",
		After:  time.Duration(seconds) * time.Second,
		Models: cfg.FirstEventHedgeModels,
	}
}
