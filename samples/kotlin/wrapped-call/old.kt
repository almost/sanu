class Mail(private val limits: Limits) {
    fun deliver(order: Order) {
        send(limits, standard, order.requestId(), retryPolicy, deadlineMillis)
    }
}
