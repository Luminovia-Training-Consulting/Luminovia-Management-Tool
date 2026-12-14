#!/usr/bin/env python3
"""Finite, disabled-by-default SMTP outbox worker. Never run in a browser.

Only database-issued leases and the service-only prepare RPC can supply a
recipient. SMTP acceptance cannot be committed atomically with PostgreSQL:
ambiguous DATA/finish failures are fenced as uncertain, never blindly resent.
"""

from __future__ import annotations

import argparse
import hmac
import ipaddress
import json
import os
import re
import signal
import smtplib
import socket
import ssl
import stat
import sys
import time
from dataclasses import dataclass
from datetime import datetime, timezone
from decimal import Decimal
from email.message import EmailMessage
from email.policy import SMTP
from email.utils import formatdate
from http.client import HTTPException
from typing import Any
from urllib.error import HTTPError, URLError
from urllib.parse import urlsplit
from urllib.request import HTTPRedirectHandler, ProxyHandler, Request, build_opener
from uuid import UUID, uuid4
from zoneinfo import ZoneInfo, ZoneInfoNotFoundError


class ConfigurationError(Exception):
    """Deliberately contains no configuration values or credentials."""


class RpcError(Exception):
    """Deliberately contains no server response, URL, or request headers."""


class WorkerDeadline(Exception):
    """Interrupt even a peer that keeps a per-socket timeout alive."""


# Log only worker-defined reasons. Transport responses can contain recipient data.
DELIVERY_LOG_REASONS = frozenset({
    "payload_invalid",
    "smtp_relay_config",
    "smtp_sender_rejected",
    "smtp_recipient_rejected",
    "smtp_data_rejected",
    "smtp_explicit_rejection",
    "smtp_ambiguous",
    "smtp_tls",
    "smtp_connection",
    "worker_deadline",
})

SCOPED_NOTICE_SUBJECTS = {
    "academy_course_enrolled": ("Du wurdest in einen Kurs eingeschrieben", "You were enrolled in a course"),
    "assignment_change": ("Änderung zu deinem Auftrag", "Update to your assignment"),
    "assignment_withdrawal_requested": ("Rücktritt vom Auftrag angefragt", "Assignment withdrawal requested"),
    "assignment_withdrawal_approved": ("Rücktritt vom Auftrag genehmigt", "Assignment withdrawal approved"),
    "assignment_withdrawal_rejected": ("Rücktritt vom Auftrag abgelehnt", "Assignment withdrawal refused"),
    "assignment_withdrawal_withdrawn": ("Rücktrittsanfrage zurückgezogen", "Assignment withdrawal cancelled"),
    "calendar_invitation": ("Neue Kalendereinladung", "New calendar invitation"),
    "chat_message": ("Neue Chatnachricht", "New chat message"),
    "claim_confirmed": ("Dein Kursauftrag ist bestätigt", "Your course assignment is confirmed"),
    "claim_cancelled": ("Ein Auftrag wurde abgesagt", "An assignment was cancelled"),
    "contract_available": ("Ein Vertrag liegt vor", "A contract is available"),
    "contract_expiring": ("Ein Vertrag läuft bald ab", "A contract is expiring"),
    "course_schedule_changed": ("Kurstermine wurden geändert", "Course dates have changed"),
    "course_resource_shared": ("Neue Kursunterlagen", "New course materials"),
    "course_question": ("Neue Kursfrage", "New course question"),
    "course_answer": ("Antwort auf eine Kursfrage", "Reply to a course question"),
    "course_offer_published": ("Neuer Kursauftrag", "New course assignment"),
    "course_quiz_published": ("Neuer Kurstest", "New course quiz"),
    "course_assignment_published": ("Neue Kursaufgabe", "New course task"),
    "course_assignment_feedback": ("Feedback zu einer Kursaufgabe", "Course task feedback"),
    "course_assignment_removal_appeal": ("Einspruch zu einer Kurszuweisung", "Course assignment removal appeal"),
    "course_weighted_grade_released": ("Kursnote freigegeben", "Course grade released"),
    "course_text_exam_graded": ("Klausur bewertet", "Exam graded"),
    "course_attendance_updated": ("Anwesenheit aktualisiert", "Attendance updated"),
    "course_start_due": ("Ein Kurs startet bald", "A course starts soon"),
    "course_start_escalated": ("Kursstart braucht Aufmerksamkeit", "Course start needs attention"),
    "course_completion_issued": ("Kursabschluss bestätigt", "Course completion issued"),
    "course_completion_revoked": ("Kursabschluss widerrufen", "Course completion revoked"),
    "course_preparation_updated": ("Kursvorbereitung aktualisiert", "Course preparation updated"),
    "delivery_submitted": ("Durchführung zur Prüfung eingereicht", "Course delivery submitted for review"),
    "delivery_confirmed": ("Durchführung bestätigt", "Course delivery confirmed"),
    "delivery_disputed": ("Einwand zur Durchführung", "Course delivery disputed"),
    "delivery_correction_requested": ("Korrektur der Durchführung angefragt", "Course delivery correction requested"),
    "delivery_customer_confirmed": ("Unternehmen hat die Durchführung bestätigt", "Company confirmed course delivery"),
    "forum_reply": ("Neue Antwort im Forum", "New forum reply"),
    "portal_announcement": ("Neue Ankündigung", "New announcement"),
    "invoice_received_for_review": ("Neue Rechnung zur Prüfung", "New invoice to review"),
    "invoice_review_requested": ("Rechnungsprüfung angefragt", "Invoice review requested"),
    "invoice_submitted": ("Rechnung eingereicht", "Invoice submitted"),
    "invoice_approved": ("Rechnung freigegeben", "Invoice approved"),
    "invoice_paid": ("Rechnung bezahlt", "Invoice paid"),
    "invoice_fully_credited": ("Rechnung vollständig gutgeschrieben", "Invoice fully credited"),
    "invoice_rejected": ("Rechnung abgelehnt", "Invoice rejected"),
    "invoice_cancelled": ("Rechnung storniert", "Invoice cancelled"),
    "invoice_exception_available": ("Ausnahmerechnung freigegeben", "Exception invoice available"),
    "invoice_exception_revoked": ("Freigabe der Ausnahmerechnung widerrufen", "Exception invoice approval revoked"),
    "invoice_series_available": ("Rechnungsserie freigegeben", "Invoice series available"),
    "invoice_series_revoked": ("Freigabe der Rechnungsserie widerrufen", "Invoice series approval revoked"),
    "invoice_correction_proposed": ("Rechnungskorrektur vorgeschlagen", "Invoice correction proposed"),
    "invoice_correction_acknowledged": ("Rechnungskorrektur bestätigt", "Invoice correction acknowledged"),
    "invoice_correction_disputed": ("Einwand zur Rechnungskorrektur", "Invoice correction disputed"),
    "invoice_correction_withdrawn": ("Rechnungskorrektur zurückgezogen", "Invoice correction withdrawn"),
    "invoice_correction_repayment_recorded": ("Rückzahlung erfasst", "Repayment recorded"),
    "invoice_correction_repayment_voided": ("Rückzahlung storniert", "Repayment voided"),
    "job_matching": ("Ein Kursauftrag passt zu deinem Profil", "A course assignment matches your profile"),
    "job_reopened": ("Kursauftrag wieder ausgeschrieben", "Course assignment reopened"),
    "job_waitlist_available": ("Auftrag von der Warteliste verfügbar", "Waitlisted assignment available"),
    "partial_teaching_replacement": ("Vertretung für Unterrichtstermine", "Substitute for teaching sessions"),
    "payment_received": ("Zahlung eingegangen", "Payment received"),
    "qualification_expiring": ("Eine Qualifikation läuft bald ab", "A qualification is expiring"),
    "readiness_task": ("Aufgabe zur Kursvorbereitung", "Course readiness task"),
    "replacement_available": ("Vertretungsauftrag verfügbar", "Substitute assignment available"),
    "replacement_completed": ("Vertretungsauftrag abgeschlossen", "Substitute assignment completed"),
    "session_reminder": ("Erinnerung an einen Kurstermin", "Course session reminder"),
    "substitution_proposed": ("Neue Vertretung vorgeschlagen", "Substitute proposed"),
    "substitution_closed": ("Vertretungsvorgang abgeschlossen", "Substitution closed"),
    "support_update": ("Neue Meldung vom Support", "Support update"),
    "task_assigned": ("Neue Aufgabe zugewiesen", "New task assigned"),
    "task_due": ("Eine Aufgabe ist fällig", "A task is due"),
    "timesheet_reviewed": ("Stundennachweis geprüft", "Timesheet reviewed"),
    "website_enquiry": ("Neue Anfrage über die Website", "New website enquiry"),
}

SCOPED_NOTICE_INTROS = {
    "academy_course_enrolled": (
        "Du kannst den Kurs und seine Termine jetzt im Lernportal ansehen.",
        "You can now view the course and its schedule in the learning portal.",
    ),
    "calendar_invitation": (
        "Du wurdest zu einem Termin eingeladen. Im Portal findest du die Zeiten und kannst reagieren.",
        "You have been invited to an event. Open the portal for the times and to respond.",
    ),
    "chat_message": (
        "Du hast eine neue Chatnachricht erhalten. Öffne den Chat über dein Benachrichtigungsfach.",
        "You have received a new chat message. Open the conversation from your notification inbox.",
    ),
    "course_schedule_changed": (
        "Der Kursplan wurde geändert. Die aktuellen Termine und Uhrzeiten findest du im Portal.",
        "The course schedule has changed. Open the portal to see the current dates and times.",
    ),
    "invoice_received_for_review": (
        "Eine Rechnung wartet auf deine Prüfung. Öffne die Benachrichtigung, um zur Rechnung zu gelangen.",
        "An invoice is ready for your review. Open the notification to access the invoice.",
    ),
}

ASSIGNMENT_CHANGE_COPY = {
    "submitted": (
        ("Neuer Änderungsantrag zum Auftrag", "Ein Änderungsantrag wurde eingereicht."),
        ("New assignment change request", "An assignment change request has been submitted."),
    ),
    "awaiting_response": (
        ("Auftragsänderung wartet auf Antwort", "Der Änderungsantrag wartet auf eine Rückmeldung."),
        ("Assignment change awaiting a response", "The assignment change request is awaiting a response."),
    ),
    "accepted": (
        ("Auftragsänderung angenommen", "Der Änderungsantrag wurde angenommen."),
        ("Assignment change accepted", "The assignment change request has been accepted."),
    ),
    "rejected": (
        ("Auftragsänderung abgelehnt", "Der Änderungsantrag wurde abgelehnt."),
        ("Assignment change rejected", "The assignment change request has been rejected."),
    ),
    "withdrawn": (
        ("Auftragsänderung zurückgezogen", "Der Änderungsantrag wurde zurückgezogen."),
        ("Assignment change withdrawn", "The assignment change request has been withdrawn."),
    ),
    "applied": (
        ("Auftragsänderung übernommen", "Die genehmigte Änderung wurde in den Auftrag übernommen."),
        ("Assignment change applied", "The approved change has been applied to the assignment."),
    ),
    "rescheduled": (
        ("Kurstermine umgebucht", "Die Terminänderung wurde übernommen. Die neuen Unterrichtszeiten findest du im Portal."),
        ("Course rescheduled", "The schedule change has been applied. Open the portal for the new teaching times."),
    ),
    "cancelled": (
        ("Kursauftrag abgesagt", "Der Auftrag wurde nach dem Änderungsantrag abgesagt."),
        ("Course assignment cancelled", "The assignment has been cancelled following the change request."),
    ),
}

CUSTOMER_ORDER_RECEIPT_COPY = {
    "customer_order_submitted": {
        "de": ("Ihr Kursauftrag ist eingegangen", "Wir haben Ihren Kursauftrag erhalten. Den aktuellen Stand sehen Sie im Unternehmensportal."),
        "en": ("We received your course order", "Your course order has been submitted. You can check its status in the company portal."),
    },
    "customer_order_lecturer_confirmed": {
        "de": ("Ein Kursauftrag wurde übernommen", "Eine Lehrkraft hat einen Ihrer Kursaufträge übernommen. Im Unternehmensportal können Sie die Übernahme ansehen und bestätigen."),
        "en": ("A lecturer accepted a course assignment", "A lecturer has accepted one of your course assignments. You can review and confirm the assignment in the company portal."),
    },
}


def checked_url(value: str, *, allow_backend_path: bool = False) -> str:
    try:
        url = urlsplit(value)
        local = ipaddress.ip_address(url.hostname or "").is_loopback
    except ValueError:
        local = False
    try:
        port = url.port
        if (
                not url.hostname
                or url.username is not None
                or url.password is not None
                or url.query
                or url.fragment
                or any(ord(char) <= 32 or ord(char) == 127 for char in value)
                or "\\" in value
                or (url.scheme != "https" and not (url.scheme == "http" and local))
                or (url.path.rstrip("/") not in (["", "/backend"] if allow_backend_path else [""]))
                or (port is not None and not 1 <= port <= 65535)
        ):
            raise ConfigurationError("invalid_url")
    except (ValueError, UnboundLocalError):
        raise ConfigurationError("invalid_url") from None
    return value.rstrip("/")


def valid_email(value: Any) -> bool:
    return (
            isinstance(value, str)
            and len(value) <= 254
            and re.fullmatch(r"[A-Za-z0-9.!#$%&'*+/=?^_`{|}~-]+@[A-Za-z0-9](?:[A-Za-z0-9.-]*[A-Za-z0-9])?\.[A-Za-z]{2,63}", value) is not None
            and ".." not in value
    )


def integer(env: dict[str, str], key: str, default: int, minimum: int, maximum: int) -> int:
    try:
        value = int(env.get(key, str(default)))
    except ValueError:
        raise ConfigurationError("invalid_number") from None
    if not minimum <= value <= maximum:
        raise ConfigurationError("invalid_number")
    return value


# These workers ship as individual scripts under python -I. The Unix client
# must remain self-contained in each artifact. Never fall back after dispatch.
def native_mail_key(env: dict[str, str]) -> str | None:
    enabled = env.get("PORTAL_RUST_MAIL_WORKER", "0")
    storage = env.get("PORTAL_RUST_STORAGE_ONLY", "0")
    if storage not in ("0", "1") or (storage == "1" and (enabled != "1" or env.get("PORTAL_NOTIFICATION_SERVICE_KEY"))):
        raise ConfigurationError("invalid_native_mail_configuration")
    if enabled == "0":
        return None
    path = env.get("LUMINOVIA_MAIL_WORKER_KEY_FILE", "")
    if enabled != "1" or not os.path.isabs(path) or "\0" in path:
        raise ConfigurationError("invalid_native_mail_configuration")
    try:
        read_native_key(path)
    except (OSError, ValueError):
        raise ConfigurationError("invalid_native_mail_configuration") from None
    return path


def read_native_key(key_file: str) -> bytes:
    fd = os.open(key_file, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    try:
        meta = os.fstat(fd)
        if not stat.S_ISREG(meta.st_mode) or meta.st_mode & 0o077 or meta.st_size not in (64, 65):
            raise ValueError
        raw = os.read(fd, 66)
        if len(raw) != meta.st_size:
            raise ValueError
        key = raw.removesuffix(b"\n")
    finally:
        os.close(fd)
    if not re.fullmatch(rb"[0-9a-fA-F]{64}", key):
        raise ValueError
    return key


def native_mail_call(key_file: str, name: str, args: dict[str, Any], timeout: float, limit: int) -> Any:
    deadline = time.monotonic() + timeout
    key = read_native_key(key_file)
    payload = name.encode("ascii") + b"\0" + json.dumps(args, separators=(",", ":"), allow_nan=False).encode()
    if len(payload) > 8192:
        raise ValueError
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as peer:
        def bounded() -> None:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise TimeoutError
            peer.settimeout(remaining)

        def receive(count: int) -> bytes:
            data = bytearray()
            while len(data) < count:
                bounded()
                part = peer.recv(count - len(data))
                if not part:
                    raise ConnectionError
                data.extend(part)
            return bytes(data)

        bounded()
        peer.connect("/run/luminovia-mail/mail.sock")
        challenge = receive(32)
        tag = hmac.digest(key, b"\x01mail" + challenge + payload, "sha256")
        bounded()
        peer.sendall(len(payload).to_bytes(4, "big") + tag + payload)
        size = int.from_bytes(receive(4), "big")
        if not 1 <= size <= limit:
            raise ValueError
        signature, reply = receive(32), receive(size)
        if not hmac.compare_digest(signature, hmac.digest(key, b"\x02mail" + challenge + reply, "sha256")):
            raise ValueError
        response = json.loads(reply)
        if not isinstance(response, dict) or set(response) != {"data", "error"} or response["error"] is not None:
            raise ValueError
        return response["data"]


@dataclass(frozen=True, repr=False)
class Config:
    api_url: str
    service_key: str
    portal_url: str
    smtp_username: str
    smtp_password: str
    smtp_host: str = "127.0.0.1"
    smtp_port: int = 2526
    batch: int = 10
    timeout: int = 15
    academy: bool = False
    native_key_file: str | None = None

    @classmethod
    def from_env(cls, env: dict[str, str]) -> "Config":
        native = native_mail_key(env)
        service_key = "" if native else env.get("PORTAL_NOTIFICATION_SERVICE_KEY", "")
        username = env.get("PORTAL_NOTIFICATION_SMTP_USERNAME", "relay@example.invalid")
        password = env.get("PORTAL_NOTIFICATION_SMTP_PASSWORD", "")
        if (
                (not native and not service_key)
                or len(service_key) > 8192
                or any(char.isspace() for char in service_key)
                or not valid_email(username)
                or not password
                or len(password) > 1024
                or "\x00" in password
        ):
            raise ConfigurationError("missing_or_invalid_credentials")
        port = integer(env, "PORTAL_NOTIFICATION_SMTP_PORT", 2526, 1, 65535)
        if port != 2526:
            raise ConfigurationError("smtp_relay_port_required")
        mode = env.get("PORTAL_NOTIFICATION_EDITION", "internal")
        api_url = "" if native else env.get("PORTAL_NOTIFICATION_API_URL", "")
        if mode not in {"academy", "internal"} or (not native and mode == "academy" and api_url != "http://api-gw:8000"):
            raise ConfigurationError("invalid_worker_route")
        return cls(
            native_key_file=native,
            api_url=api_url if native or mode == "academy" else checked_url(api_url, allow_backend_path=True),
            service_key=service_key,
            portal_url=checked_url(env.get("PORTAL_NOTIFICATION_APP_ORIGIN", "")),
            smtp_username=username,
            smtp_password=password,
            smtp_host="mail-relay" if mode == "academy" else "127.0.0.1",
            smtp_port=port,
            batch=integer(env, "PORTAL_NOTIFICATION_BATCH", 10, 1, 20),
            timeout=integer(env, "PORTAL_NOTIFICATION_TIMEOUT_SECONDS", 15, 1, 20),
            academy=mode == "academy",
        )


class NoRedirect(HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        # Do not forward the service key to a redirected destination.
        return None


class RpcClient:
    def __init__(self, config: Config):
        self.config = config
        if config.native_key_file:
            return
        local_rpc = urlsplit(config.api_url).hostname
        try:
            use_direct_route = config.academy or ipaddress.ip_address(local_rpc).is_loopback
        except ValueError:
            use_direct_route = False
        handlers = [ProxyHandler({}), NoRedirect()] if use_direct_route else [NoRedirect()]
        self.opener = build_opener(*handlers)

    def call(self, name: str, payload: dict[str, Any]) -> Any:
        if name not in {
            "lease_notification_emails",
            "refresh_notification_reminders",
            "prepare_notification_email",
            "finish_notification_email",
        }:
            raise RpcError("rpc_not_allowed")
        if self.config.native_key_file:
            try:
                return native_mail_call(self.config.native_key_file, name, payload, self.config.timeout, 65536)
            except (OSError, ValueError, RecursionError):
                raise RpcError("rpc_unavailable") from None
        request = Request(
            f"{self.config.api_url}/rest/v1/rpc/{name}",
            data=json.dumps(payload, separators=(",", ":")).encode("utf-8"),
            headers={
                "Content-Type": "application/json",
                "Accept": "application/json",
                "apikey": self.config.service_key,
                "Authorization": f"Bearer {self.config.service_key}",
            },
            method="POST",
        )
        try:
            with self.opener.open(request, timeout=self.config.timeout) as response:
                body = response.read(65537)
                if response.status != 200 or len(body) > 65536:
                    raise RpcError("rpc_response_invalid")
                return json.loads(body)
        except HTTPError as error:
            error.close()
            raise RpcError("rpc_unavailable") from None
        except (HTTPException, URLError, OSError, ValueError):
            raise RpcError("rpc_unavailable") from None


def canonical_uuid(value: Any) -> bool:
    try:
        return isinstance(value, str) and str(UUID(value)) == value
    except (ValueError, AttributeError):
        return False


def lease_valid(value: Any) -> bool:
    return (
            isinstance(value, dict)
            and canonical_uuid(value.get("id"))
            and canonical_uuid(value.get("lease_token"))
    )


def course_offer_valid(offer: Any) -> bool:
    if not (
            isinstance(offer, dict)
            and canonical_uuid(offer.get("id"))
            and isinstance(offer.get("title"), str)
            and 1 <= len(offer["title"]) <= 200
            and isinstance(offer.get("description"), str)
            and len(offer["description"]) <= 12000
            and isinstance(offer.get("internal"), bool)
            and "quote" in offer
    ):
        return False
    quote = offer["quote"]
    return quote is None or (
            isinstance(quote, dict)
            and quote.get("currency") in ("EUR", "AUD", "USD", "CHF")
            and isinstance(quote.get("total_amount"), str)
            and re.fullmatch(r"[0-9]{1,14}(?:\.[0-9]{1,2})?", quote["total_amount"]) is not None
    )


def prepared_valid(value: Any, lease: dict[str, str]) -> bool:
    return (
            lease_valid(value)
            and value["id"] == lease["id"]
            and value["lease_token"] == lease["lease_token"]
            and valid_email(value.get("recipient"))
            and value.get("locale") in ("de", "en")
            and isinstance(value.get("kind"), str)
            and value.get("message_id") == f"<luminovia-notification.{lease['id']}@luminovia.org>"
            and (value.get("kind") != "course_offer_published" or course_offer_valid(value.get("offer")))
            and ("course_heading" not in value or (
                isinstance(value["course_heading"], str) and len(value["course_heading"]) <= 200
            ))
            and ("course_job_id" not in value or canonical_uuid(value["course_job_id"]))
            and (
                "assignment_change" not in value or (
                    value["kind"] == "assignment_change"
                    and isinstance(value["assignment_change"], dict)
                    and canonical_uuid(value["assignment_change"].get("id"))
                    and isinstance(value["assignment_change"].get("state"), str)
                    and value["assignment_change"]["state"] in ASSIGNMENT_CHANGE_COPY
                )
            )
            and (
                "customer_order_request_id" not in value
                or (value["kind"] in CUSTOMER_ORDER_RECEIPT_COPY and canonical_uuid(value["customer_order_request_id"]))
            )
    )


def course_offer_content(offer: dict[str, Any], portal_url: str, german: bool) -> tuple[str, str]:
    title = " ".join(offer["title"].split())
    subject = f"Luminovia: {'Neuer Kursauftrag' if german else 'New course assignment'} – {title}"
    if offer["internal"]:
        intro = "Hallo! Für dein Unternehmen gibt es einen neuen internen Kursauftrag." if german else "Hi! There is a new internal course assignment for your company."
        fee = "Interner Auftrag ohne separates Honorar." if german else "Internal assignment with no separate fee."
    else:
        intro = "Hallo! Wir haben einen neuen Kursauftrag in der Stellenbörse veröffentlicht." if german else "Hi! We’ve published a new course assignment on the job board."
        quote = offer["quote"]
        if quote is None:
            fee = "Dein persönliches Honorar ist derzeit nicht verfügbar. Bitte prüfe das Angebot im Portal." if german else "Your individual fee is currently unavailable. Please check the offer in the portal."
        else:
            amount = f"{Decimal(quote['total_amount']):,.2f}"
            if german:
                amount = amount.translate(str.maketrans(",.", ".,"))
            label = "Dein Honorar für den gesamten Auftrag" if german else "Your fee for the entire assignment"
            fee = f"{label}: {amount} {quote['currency']}"
    action = "Auftrag im Portal ansehen und anmelden:" if german else "Sign in to view the assignment:"
    preferences = "Deine E-Mail-Einstellungen kannst du im Portal ändern." if german else "You can change your email preferences in the portal."
    period = ""
    try:
        dates = offer.get("period", {})
        zone = ZoneInfo(dates["time_zone"])
        start = datetime.fromisoformat(dates["starts_at"])
        end = datetime.fromisoformat(dates["ends_at"])
        if start.tzinfo is not None and end.tzinfo is not None and start < end:
            format_time = "%d.%m.%Y %H:%M" if german else "%Y-%m-%d %H:%M"
            first = start.astimezone(zone).strftime(format_time)
            last = end.astimezone(zone).strftime(format_time)
            label = "Durchführungszeitraum" if german else "Course period"
            period = f"{label}: {first} – {last} ({zone.key})"
    except (AttributeError, KeyError, TypeError, ValueError, ZoneInfoNotFoundError):
        pass
    body = "\n\n".join(filter(None, (
        intro, title, period, offer["description"].strip(), fee,
        f"{action}\n{portal_url}/jobs/{offer['id']}", preferences,
    )))
    return subject, f"{body}\n"


def make_message(config: Config, delivery: dict[str, Any]) -> EmailMessage:
    german = delivery["locale"] == "de"
    language = 0 if german else 1
    kind = delivery["kind"]
    fallback = (
        ("Neue Akademie-Benachrichtigung", "New academy notification") if config.academy
        else ("Neue Benachrichtigung", "New notification")
    )
    localized_subjects = SCOPED_NOTICE_SUBJECTS.get(kind, fallback)
    subject = localized_subjects[language]
    intro = SCOPED_NOTICE_INTROS.get(kind, localized_subjects)[language]
    closing = "Melde dich an, um die Meldung sicher zu öffnen. Deine E-Mail-Einstellungen kannst du im Portal ändern." if german else "Sign in to open the update securely. You can change your email preferences in the portal."
    message = EmailMessage(policy=SMTP)
    message["From"] = f"Luminovia <{config.smtp_username}>"
    message["To"] = delivery["recipient"]
    message["Subject"] = subject if config.academy else f"Luminovia: {subject}"
    message["Date"] = formatdate(localtime=False, usegmt=True)
    message["Message-ID"] = delivery["message_id"]
    customer_order_copy = CUSTOMER_ORDER_RECEIPT_COPY.get(kind)
    if not config.academy and customer_order_copy:
        subject, body = customer_order_copy[delivery["locale"]]
        request_id = delivery.get("customer_order_request_id")
        path = f"/client?request={request_id}" if canonical_uuid(request_id) else "/client"
        message.replace_header("Subject", f"Luminovia: {subject}")
        message.set_content(f"{body}\n\n{config.portal_url}{path}\n", charset="utf-8")
        return message
    if not config.academy and kind == "course_offer_published":
        subject, body = course_offer_content(delivery["offer"], config.portal_url, german)
        message.replace_header("Subject", subject)
        message.set_content(body, charset="utf-8", cte="quoted-printable")
        return message
    if config.academy:
        message.replace_header("Message-ID", f"<academy-notification.{delivery['id']}@{urlsplit(config.portal_url).hostname}>")
        message["X-Luminovia-Notification-Lease"] = f"{delivery['id']} {delivery['lease_token']}"
    heading = " ".join(delivery.get("course_heading", "").split())
    job = delivery.get("course_job_id")
    path = f"/jobs/{job}" if not config.academy and canonical_uuid(job) else "/notifications"
    if not config.academy and kind == "assignment_change" and "assignment_change" in delivery:
        change = delivery["assignment_change"]
        subject, intro = ASSIGNMENT_CHANGE_COPY[change["state"]][language]
        message.replace_header("Subject", f"Luminovia: {subject}")
        path = f"/changes/{change['id']}"
    if heading:
        message.replace_header("Subject", f"{message['Subject']} – {heading}")
    parts = (intro, heading, f"{config.portal_url}{path}", closing)
    message.set_content("\n\n".join(filter(None, parts)) + "\n", charset="utf-8")
    return message


def smtp_delivery(config: Config, delivery: dict[str, Any]) -> tuple[str, str | None]:
    """Submit to the loopback-only relay and preserve uncertainty after the DATA boundary."""
    if config.smtp_host != ("mail-relay" if config.academy else "127.0.0.1") or config.smtp_port != 2526:
        return "failed", "smtp_relay_config"
    connection = None
    data_started = False
    try:
        connection = smtplib.SMTP(config.smtp_host, config.smtp_port, timeout=config.timeout)
        connection.ehlo()
        connection.login(config.smtp_username, config.smtp_password)
        code, _ = connection.mail(config.smtp_username)
        if code != 250:
            return ("retry" if 400 <= code < 500 else "failed", "smtp_sender_rejected")
        code, _ = connection.rcpt(delivery["recipient"])
        if code not in (250, 251):
            return ("retry" if 400 <= code < 500 else "failed", "smtp_recipient_rejected")
        message = make_message(config, delivery)
        data_started = True
        code, _ = connection.data(message.as_bytes())
        if code != 250:
            return ("retry" if 400 <= code < 500 else "failed", "smtp_data_rejected")
        return "accepted", None
    except smtplib.SMTPResponseException as error:
        # A negative SMTP response explicitly rejects this operation. Unlike a
        # lost final DATA reply, a documented 4xx rejection is safe to retry.
        return ("retry" if 400 <= error.smtp_code < 500 else "failed", "smtp_explicit_rejection")
    except ssl.SSLError:
        return ("uncertain", "smtp_ambiguous") if data_started else ("failed", "smtp_tls")
    except WorkerDeadline:
        return ("uncertain", "worker_deadline") if data_started else ("retry", "worker_deadline")
    except (OSError, smtplib.SMTPException):
        return ("uncertain", "smtp_ambiguous") if data_started else ("retry", "smtp_connection")
    finally:
        if connection is not None:
            # QUIT failure after DATA acceptance must not cause a resend.
            try:
                connection.close()
            except (OSError, smtplib.SMTPException):
                pass


def _run(config, rpc, sender, result, deadline, record=None):
    batch_started = time.monotonic()

    def log(event, start, **fields):
        if record is not None:
            record(event, duration_ms=round((time.monotonic() - start) * 1000), **fields)

    if not config.academy:
        started = time.monotonic()
        try:
            refreshed = rpc.call("refresh_notification_reminders", {"p_limit": 100})
            if type(refreshed) is not int or not 0 <= refreshed <= 100000:
                raise RpcError("invalid_reminder_count")
        except RpcError:
            log("reminders_refresh_failed", started)
            raise
        log("reminders_refreshed", started, count=refreshed)
    started = time.monotonic()
    try:
        leases = rpc.call("lease_notification_emails", {"p_limit": config.batch})
        if (
            not isinstance(leases, list)
            or len(leases) > config.batch
            or not all(map(lease_valid, leases))
            or len({lease["id"] for lease in leases}) != len(leases)
        ):
            raise RpcError("invalid_leases")
    except RpcError:
        log("message_lease_failed", started)
        raise
    log("messages_leased", started, count=len(leases))
    for ordinal, lease in enumerate(leases, start=1):
        if time.monotonic() >= deadline:
            result["rpc_errors"] += 1
            log("batch_deadline_reached", batch_started, ordinal=ordinal)
            break
        parameters = {"p_id": lease["id"], "p_lease_token": lease["lease_token"]}
        started = time.monotonic()
        try:
            delivery = rpc.call("prepare_notification_email", parameters)
        except RpcError:
            result["rpc_errors"] += 1
            log("prepare_failed", started, ordinal=ordinal)
            # Unknown whether prepare committed. Do not send or release the
            # lease: expired sending becomes uncertain; expired leased retries.
            continue
        if delivery is None:
            result["suppressed"] += 1
            log("message_suppressed", started, ordinal=ordinal)
            continue
        log("prepare_complete", started, ordinal=ordinal)
        started = time.monotonic()
        if not prepared_valid(delivery, lease):
            outcome, error = "failed", "payload_invalid"
        else:
            outcome, error = sender(config, delivery)
        result[outcome] += 1
        reason_fields = {}
        if error is not None:
            reason_fields["reason"] = (
                error if isinstance(error, str) and error in DELIVERY_LOG_REASONS
                else "unclassified"
            )
        log("delivery_decided", started, ordinal=ordinal, outcome=outcome, **reason_fields)
        if time.monotonic() >= deadline:
            # The batch alarm may have been handled inside SMTP so its exact
            # stage can be recorded. Permit one separately bounded completion
            # call, including a peer that continually drips response bytes.
            signal.setitimer(signal.ITIMER_REAL, config.timeout)
        started = time.monotonic()
        try:
            finished = rpc.call("finish_notification_email", {
                **parameters,
                "p_outcome": outcome,
                "p_error_code": error,
            })
            if finished is not True:
                result["rpc_errors"] += 1
            log("finish_complete" if finished is True else "finish_failed", started, ordinal=ordinal)
        except RpcError:
            result["rpc_errors"] += 1
            log("finish_failed", started, ordinal=ordinal)
            # In particular, never resend after SMTP accepted but finish failed.


def run(config: Config, rpc: RpcClient | Any = None, sender=None, *, budget_seconds=240, record=None) -> dict[str, int]:
    """Linux worker: 240s wall budget plus at most one 20s completion RPC.

    The alarm interrupts slow/dripping peers as well as ordinary socket waits.
    An interrupted SMTP DATA is uncertain. An API interruption leaves its
    server-side lease fenced, rather than falsely reporting success.
    """
    if not 0 < budget_seconds <= 240:
        raise ConfigurationError("invalid_worker_budget")
    result = {key: 0 for key in ("accepted", "retry", "failed", "uncertain", "suppressed", "rpc_errors")}
    previous_handler = signal.getsignal(signal.SIGALRM)
    previous_timer = signal.getitimer(signal.ITIMER_REAL)
    if previous_timer[0] > 0:
        raise ConfigurationError("worker_already_timed")

    def expire(_signal, _frame):
        raise WorkerDeadline()

    signal.signal(signal.SIGALRM, expire)
    signal.setitimer(signal.ITIMER_REAL, budget_seconds)
    try:
        _run(config, rpc or RpcClient(config), sender or smtp_delivery, result, time.monotonic() + budget_seconds, record)
    except WorkerDeadline:
        result["rpc_errors"] += 1
    finally:
        signal.setitimer(signal.ITIMER_REAL, 0)
        signal.signal(signal.SIGALRM, previous_handler)
    return result


def main(argv=None, env=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--run", action="store_true", help="Permit one finite delivery batch; also requires explicit environment opt-in")
    parser.add_argument("--check", action="store_true", help="Validate configuration without network calls or leases")
    parser.add_argument("--watch-academy", action="store_true", help="Wait between finite batches inside the private academy worker")
    args = parser.parse_args(argv)
    env = dict(os.environ) if env is None else env
    rust_notice_delivery = env.get("PORTAL_RUST_NOTICE_DELIVERY", "0")
    if rust_notice_delivery not in ("0", "1"):
        print('{"status":"configuration_error","error":"invalid_notice_delivery_setting"}')
        return 2
    if rust_notice_delivery == "1":
        # Rust owns notice delivery; this worker remains available for config/auth duties.
        print('{"status":"disabled","network_calls":0}')
        return 0
    if not args.run and not args.check:
        print('{"status":"dry_run","network_calls":0}')
        return 0
    if env.get("PORTAL_NOTIFICATION_MAIL_ENABLED") != "true":
        print('{"status":"disabled","network_calls":0}')
        return 0
    try:
        config = Config.from_env(env)
        if args.watch_academy and (not args.run or not config.academy):
            raise ConfigurationError("watch_requires_private_academy_worker")
        if args.check:
            print('{"status":"configuration_valid","network_calls":0}')
            return 0
        while True:
            try:
                batch = str(uuid4())
                def record(event, **fields):
                    entry = {
                        "timestamp": datetime.now(timezone.utc).isoformat(),
                        "service": "notification-mail-worker",
                        "batch": batch,
                        "event": event,
                        **fields,
                    }
                    try:
                        print(json.dumps(entry, separators=(",", ":")), flush=True)
                    except OSError:
                        pass

                counts = run(config, record=record)
                print(json.dumps({"status": "batch_complete", "batch": batch, **counts}, separators=(",", ":")), flush=True)
            except RpcError:
                if not args.watch_academy:
                    raise
                print('{"status":"rpc_unavailable"}', file=sys.stderr, flush=True)
            if not args.watch_academy:
                return int(any(counts[key] for key in ("retry", "failed", "uncertain", "rpc_errors")))
            time.sleep(60)
    except ConfigurationError:
        print('{"status":"configuration_invalid"}', file=sys.stderr)
        return 2
    except RpcError:
        print('{"status":"rpc_unavailable"}', file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
