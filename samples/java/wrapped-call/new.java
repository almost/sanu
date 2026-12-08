class Mail {
    void deliver(Order order) {
        send(limits, priority, order.requestID(), retryPolicy, deadlineMillis);
    }
}
