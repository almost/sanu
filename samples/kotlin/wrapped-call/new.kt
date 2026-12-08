class Mail(private val limits: Limits) {
    fun deliver(order: Order) {
        send(limits, priority, order.requestId(), retryPolicy, deadlineMillis)
    }
}
