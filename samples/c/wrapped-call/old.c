#include <stddef.h>

int deliver(struct mail *mail, size_t length) {
    return send(mail->limits, standard, mail->request_id, retry_policy, length);
}
