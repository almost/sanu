package mail

func deliver(limits Limits, requestID string) error {
	return send(limits, priority, requestID, retryPolicy, deadlineMillis)
}
