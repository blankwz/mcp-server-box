package main

import (
	"errors"
	"flag"
	"fmt"
	"os"
	_ "time/tzdata"

	"mcp-server-box/gemini-web-bridge/internal/app"
)

func main() {
	if err := app.Main(os.Args[1:]); err != nil {
		if errors.Is(err, flag.ErrHelp) {
			return
		}
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
}
