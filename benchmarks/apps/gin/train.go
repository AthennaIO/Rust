//go:build train

// Writes what the processor did, for the compiler of Go to build the program again.
package main

import (
	"os"
	"os/signal"
	"runtime/pprof"
	"syscall"
)

func init() {
	file, err := os.Create("default.pgo")
	if err != nil {
		panic(err)
	}

	if err := pprof.StartCPUProfile(file); err != nil {
		panic(err)
	}

	stop := make(chan os.Signal, 1)
	signal.Notify(stop, syscall.SIGTERM)

	go func() {
		<-stop
		pprof.StopCPUProfile()
		file.Close()
		os.Exit(0)
	}()
}
