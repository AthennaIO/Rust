using System.ComponentModel.DataAnnotations;

var builder = WebApplication.CreateBuilder(args);

builder.Logging.SetMinimumLevel(LogLevel.Error);
builder.Services.AddValidation();

var app = builder.Build();

app.MapGet("/orders/{id:long}", (long id) => new Order(id, "paid", 4990));
app.MapPost("/orders/{id:long}/items", (long id, NewItem item) =>
    TypedResults.Created((string?)null, new Item(id, item.Name, item.Email, item.Quantity)));

app.Run();

public record Order(long Id, string Status, int Total);

public record Item(long Order, string Name, string Email, int Quantity);

public class NewItem
{
    [Required, MinLength(2)]
    public string Name { get; set; } = "";

    [Required, EmailAddress]
    public string Email { get; set; } = "";

    [Range(1, int.MaxValue)]
    public int Quantity { get; set; }
}
