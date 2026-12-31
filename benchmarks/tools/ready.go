// Runs a command and prints how many milliseconds it takes to answer the first request.
package main

import (
	"fmt"
	"net/http"
	"os"
	"os/exec"
	"time"
)

func main() {
	client := http.Client{Timeout: 5 * time.Second}
	command := exec.Command(os.Args[1], os.Args[2:]...)
	command.Stderr = os.Stderr
	from := time.Now()

	if err := command.Start(); err != nil {
		panic(err)
	}

	for time.Since(from) < 60*time.Second {
		request, _ := http.NewRequest("GET", "http://127.0.0.1:8080/orders/7", nil)
		request.Header.Set("Accept", "application/json")
		response, err := client.Do(request)

		if err == nil {
			response.Body.Close()

			if response.StatusCode == 200 {
				fmt.Println(float64(time.Since(from).Microseconds()) / 1000)
				return
			}
		}

		time.Sleep(time.Millisecond)
	}

	os.Exit(1)
}
