def receipt(order)
  render(<<~TEXT, order: order)
    Thank you for your order, #{order.name}.
      Total: #{order.total}
  TEXT
end
