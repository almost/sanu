struct Mail {
    let limits: Limits

    func deliver(order: Order) {
        send(limits, standard, order.requestId(), retryPolicy, deadline)
    }
}
