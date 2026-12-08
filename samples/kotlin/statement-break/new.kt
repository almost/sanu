fun total(order: Order): Int {
    val base = order.subtotal +
        order.shipping
    val tax = 25
    return base + base * tax / 100
}
