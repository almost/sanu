def receipt(order, customer)
  render(<<~TEXT, order: order, customer: customer)
    Thank you for your order, #{order.name}.
      Total: #{order.total}
  TEXT
end
