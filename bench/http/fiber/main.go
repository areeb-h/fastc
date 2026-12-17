// The benchmark app in Fiber v3: /plaintext, /json and /db?id=N.
package main

import (
	"database/sql"
	"encoding/json"
	"os"
	"runtime"
	"strconv"
	"time"

	"github.com/gofiber/fiber/v3"
	_ "github.com/mattn/go-sqlite3"
)

type message struct {
	Message string `json:"message"`
}

type item struct {
	Sku        string `json:"sku"`
	Qty        int    `json:"qty"`
	PriceCents int    `json:"price_cents"`
}

type order struct {
	ID       int     `json:"id"`
	Customer string  `json:"customer"`
	Items    []item  `json:"items"`
	Note     *string `json:"note"`
}

type total struct {
	ID         int `json:"id"`
	Items      int `json:"items"`
	TotalCents int `json:"total_cents"`
}

type world struct {
	ID           int `json:"id"`
	RandomNumber int `json:"randomNumber"`
}

func main() {
	db, err := sql.Open("sqlite3", "file:bench.db?mode=ro")
	if err != nil {
		panic(err)
	}
	db.SetMaxOpenConns(runtime.GOMAXPROCS(0))
	db.SetMaxIdleConns(runtime.GOMAXPROCS(0))
	stmt, err := db.Prepare("SELECT randomNumber FROM world WHERE id = ?")
	if err != nil {
		panic(err)
	}

	app := fiber.New()
	app.Get("/plaintext", func(c fiber.Ctx) error {
		return c.SendString("Hello, World!")
	})
	app.Get("/json", func(c fiber.Ctx) error {
		return c.JSON(message{Message: "Hello, World!"})
	})
	app.Get("/typed", func(c fiber.Ctx) error {
		return c.JSON(message{Message: "Hello, World!"})
	})
	app.Post("/orders", func(c fiber.Ctx) error {
		var o order
		if err := json.Unmarshal(c.Body(), &o); err != nil {
			return c.Status(400).SendString(err.Error())
		}
		t := total{ID: o.ID, Items: len(o.Items)}
		for _, it := range o.Items {
			t.TotalCents += it.Qty * it.PriceCents
		}
		return c.JSON(t)
	})
	app.Get("/sleep", func(c fiber.Ctx) error {
		time.Sleep(100 * time.Millisecond)
		return c.SendString("Hello, World!")
	})
	app.Get("/db", func(c fiber.Ctx) error {
		id, err := strconv.Atoi(c.Query("id"))
		if err != nil {
			return c.Status(400).SendString("id must be a number")
		}
		w := world{ID: id}
		if err := stmt.QueryRow(id).Scan(&w.RandomNumber); err == sql.ErrNoRows {
			return c.Status(404).SendString("no row")
		} else if err != nil {
			return c.Status(500).SendString(err.Error())
		}
		return c.JSON(w)
	})

	port := os.Getenv("PORT")
	if port == "" {
		port = "8080"
	}
	if err := app.Listen("127.0.0.1:"+port, fiber.ListenConfig{DisableStartupMessage: true}); err != nil {
		panic(err)
	}
}
