class OrdersController < ApplicationController
  class Item
    include ActiveModel::Model
    include ActiveModel::Attributes

    attribute :name, :string
    attribute :email, :string
    attribute :quantity, :integer

    validates :name, length: { minimum: 2 }
    validates :email, format: { with: URI::MailTo::EMAIL_REGEXP }
    validates :quantity, numericality: { only_integer: true, greater_than_or_equal_to: 1 }
  end

  def show
    render json: { id: params[:id].to_i, status: "paid", total: 4990 }
  end

  def add_item
    item = Item.new(params.permit(:name, :email, :quantity))

    if item.valid?
      render json: { order: params[:id].to_i, **item.attributes.symbolize_keys }, status: :created
    else
      render json: { errors: item.errors }, status: :unprocessable_content
    end
  end
end
