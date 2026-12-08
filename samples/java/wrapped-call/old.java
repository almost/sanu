class Mail {
    void deliver(Order order) {
        send(limits, standard, order.requestID(), retryPolicy, deadlineMillis);
    }
}
