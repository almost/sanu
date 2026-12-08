package mail

func deliver(limits Limits, requestID string) error {
	return send(limits, standard, requestID, retryPolicy, deadlineMillis)
}
