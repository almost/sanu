struct Mail {
    let limits: Limits

    func deliver(order: Order) {
        send(limits, priority, order.requestId(), retryPolicy, deadline)
    }
}
