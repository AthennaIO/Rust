// The two routes in Gin, with its own validation.
package main

import (
	"net/http"

	"github.com/gin-gonic/gin"
)

type order struct {
	ID uint64 `uri:"id" binding:"required"`
}

type newItem struct {
	Name     string `json:"name" binding:"required,min=2"`
	Email    string `json:"email" binding:"required,email"`
	Quantity int    `json:"quantity" binding:"required,min=1"`
}

func main() {
	gin.SetMode(gin.ReleaseMode)

	app := gin.New()

	app.Use(gin.Recovery())

	app.GET("/orders/:id", func(c *gin.Context) {
		var path order

		if err := c.ShouldBindUri(&path); err != nil {
			c.JSON(http.StatusBadRequest, gin.H{"error": err.Error()})
			return
		}

		c.JSON(http.StatusOK, gin.H{"id": path.ID, "status": "paid", "total": 4990})
	})

	app.POST("/orders/:id/items", func(c *gin.Context) {
		var path order
		var item newItem

		if err := c.ShouldBindUri(&path); err != nil {
			c.JSON(http.StatusBadRequest, gin.H{"error": err.Error()})
			return
		}

		if err := c.ShouldBindJSON(&item); err != nil {
			c.JSON(http.StatusUnprocessableEntity, gin.H{"error": err.Error()})
			return
		}

		c.JSON(http.StatusCreated, gin.H{
			"order": path.ID, "name": item.Name, "email": item.Email, "quantity": item.Quantity,
		})
	})

	if err := app.Run(":8080"); err != nil {
		panic(err)
	}
}
