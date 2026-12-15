// Delivery ownership is independent of the Edge ingress flags. Schema 2
// retires only the workers. The Python relay may still be required.
pub(super) const DELIVERY: &[(&str, &[&str])] = &[
    (
        "delivery",
        &[
            "deploy/hostinger/company-course-webhook/worker.mjs",
            "deploy/hostinger/notification-mail/luminovia-notification-mail.service",
            "deploy/hostinger/notification-mail/luminovia-notification-mail.timer",
            "deploy/hostinger/notification-mail/worker.env.example",
            "deploy/hostinger/notification-mail/worker.py",
            "deploy/hostinger/notification-push/luminovia-notification-push.service",
            "deploy/hostinger/notification-push/luminovia-notification-push.timer",
            "deploy/hostinger/notification-push/provenance.json",
            "deploy/hostinger/notification-push/worker.env.example",
            "deploy/hostinger/notification-push/worker.mjs",
        ],
    ),
    (
        "relay",
        &[
            "deploy/hostinger/selfhost/migrate-mail-relay-env.mjs",
            "scripts/mail-relay.py",
        ],
    ),
];
