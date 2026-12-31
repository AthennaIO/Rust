package bench;

import jakarta.validation.Valid;
import jakarta.validation.constraints.Email;
import jakarta.validation.constraints.Min;
import jakarta.validation.constraints.NotNull;
import jakarta.validation.constraints.Size;
import org.springframework.boot.SpringApplication;
import org.springframework.boot.autoconfigure.SpringBootApplication;
import org.springframework.http.HttpStatus;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.PathVariable;
import org.springframework.web.bind.annotation.PostMapping;
import org.springframework.web.bind.annotation.RequestBody;
import org.springframework.web.bind.annotation.ResponseStatus;
import org.springframework.web.bind.annotation.RestController;

@RestController
@SpringBootApplication
public class Application {
  record Order(long id, String status, int total) {}

  record NewItem(@NotNull @Size(min = 2) String name, @NotNull @Email String email, @Min(1) int quantity) {}

  record Item(long order, String name, String email, int quantity) {}

  @GetMapping("/orders/{id}")
  Order show(@PathVariable("id") long id) {
    return new Order(id, "paid", 4990);
  }

  @PostMapping("/orders/{id}/items")
  @ResponseStatus(HttpStatus.CREATED)
  Item add(@PathVariable("id") long id, @Valid @RequestBody NewItem item) {
    return new Item(id, item.name(), item.email(), item.quantity());
  }

  public static void main(String[] args) {
    SpringApplication.run(Application.class, args);
  }
}
