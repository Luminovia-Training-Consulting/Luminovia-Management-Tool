# Luminovia Academy handover and acceptance

*Draft template for the agreed order. Link supporting evidence in the private order file.*

| Handover details | Entry |
| --- | --- |
| Order and contractual annexes | [References] |
| Provider, customer and responsible operator | [Parties, roles and authorised signatories] |
| Edition, installation ID and target | [Edition, installation ID, verified domain and environment] |
| Release | [Commit, version, checksum and signature evidence] |
| Technical licence and handover | [Licence action, term, key fingerprints, hashes of signed handover files] |
| Time and reviewers | [Date, time zone and roles] |

| Check at the agreed target | Findings and evidence |
| --- | --- |
| Domain, TLS and Auth callback | [Hostname, certificate, redirect, evidence of sign-in and invitation] |
| Roles and tenant boundaries | [Permitted and denied actions for administrators, instructors, participants and accounts outside the tenant] |
| LMS and browser | [Course creation, invitation, enrolment, files, exam/attendance, supported browsers, keyboard and PWA where applicable] |
| SMTP | [Authorised sender, TLS, received Message-ID and proof of delivery] |
| Webhook | [Approved recipient, DNS/TLS, event ID, signature, retry and revocation] |
| Upgrade and recovery | [Previous and new versions, backup checksum, isolated restore target, sample of preserved accounts, courses and files, RTO/RPO and rollback procedure] |
| Operational handover | [Monitoring, backup frequency, rotation, escalation, secure contact and access channels] |
| Contract and approval records | [Licence, operations, support, inventory of rights and applicable data protection documents] |

Record the outcome of each check as passed, conditional, open or failed, with the date and responsible role. For every deviation, agree on the impact, remedy, deadline and retest. The decision is [accepted / accepted subject to written conditions / pending]. The order governs the contractual effects and any permitted handling of conditions.

The persons signing off on acceptance confirm the version tested and the recorded findings [customer representative, provider representative, date, signatures]. The private [fulfilment procedure](../../deploy/academy/README.md#private-handover-and-fulfilment-confirmation) also documents confirmed receipt of the signed files. Include its reference [receipt] in the order file.
