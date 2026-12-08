# frozen_string_literal: true

class Mailer
  def deliver(message)
    transport.send_message(message.recipient, message.subject, message.body, retries: 5)
  end
end
