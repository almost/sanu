<?php

namespace App\Mail;

class Courier
{
    public function __construct(private Transport $transport, private int $retries = 3)
    {
    }

    public function deliver(Message $message, array $recipients): bool
    {
        $sent = $this->transport->send($message->subject(), $message->body(), $recipients, $this->retries);
        $this->log->info('Delivered message to ' . count($recipients) . ' recipients', ['id' => $message->id()]);

        return $sent;
    }
}
