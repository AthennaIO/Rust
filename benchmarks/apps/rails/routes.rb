Rails.application.routes.draw do
  get "/orders/:id", to: "orders#show"
  post "/orders/:id/items", to: "orders#add_item"
end
