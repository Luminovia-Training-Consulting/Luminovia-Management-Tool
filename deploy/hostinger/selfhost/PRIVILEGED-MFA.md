# Privileged authenticator rollout and recovery

The native GoTrue TOTP transport and the PostgreSQL privileged-account requirement are independent. The transport is off in generated environments by default. The database policy starts `disabled`. It applies to active `owner` and `admin` accounts in internal and dedicated Academy installations. Evaluating a TOTP code requires an online native Auth session.

## Rehearse on an isolated candidate

Use the pinned source and a private, disposable self-hosted candidate with fictional accounts and Mailpit capture. Keep ordinary development and its password-only tests on their normal settings.

1. Generate the candidate environment using `--enable-authenticator`. For an existing isolated candidate, set `PORTAL_TOTP_ENABLED=true` in its private server environment and recreate that candidate's Auth service. Keep the notification-mail option and external delivery off. Confirm the current GoTrue image and ordinary password sign-in before proceeding.
2. Open an independent database operator session for the candidate. Verify that there are two active fictional privileged accounts and that the browser signs in with AAL1 while the policy is disabled. Change the candidate policy to `enrolment` through the operator-only database function.
3. Pair the first account in its own browser and device context. After sign-out, verify that its password alone reaches the authenticator gate and protected REST reads are denied. Verify that entering a fresh code opens the portal and permits an authorised read. Confirm that nonprivileged accounts still sign in with passwords.
4. Ask the database operator to set `required` while the second account remains unpaired and record the refusal. Pair the second account in its own browser and device context. Verify its sign-in with a fresh code, then set `required` successfully. Test a new privileged role grant with an unpaired account and record the refusal.
5. Start a password recovery for one fictional operator through Mailpit. Verify that the recovery link still requires the enrolled factor and does not open privileged portal data by itself. Complete the password change with the factor. Check that the normal password-plus-factor sign-in still works.
6. Rehearse loss of one account's only enrolled device using the incident procedure below. Start from an open AAL2 session and retain a separate sign-in context for checks. Confirm the previous session and factor cannot open protected records. Verify that password-only login gives re-enrolment, then verify protection with the newly enrolled factor and confirm the second operator remains able to sign in.
7. Record the exact source SHA and Auth image digest, policy before and after the exercise, stage outcomes, and any controls that were not exercised. Exclude secrets, authenticator QR images, OTPs, cookies and reset links from logs and screenshots.

The database policy changes used in the fictional exercise are:

```sql
select private.set_authenticator_policy('enrolment');
select private.set_authenticator_policy('required');
```

These statements address the connected database. Use the reviewed candidate identifier and the separate, private operator connection. The policy's SQL fixture uses synthetic native Auth rows. It verifies the authorization result of factor/session replacement and is separate from step-by-step GoTrue, browser and mail evidence.

## Recover a privileged account under enforcement

1. Verify the person's identity through the agreed independent channel. Record the approved exact account UUID and incident reference privately. Use a second paired operator account for ongoing portal work. When the loss might include a compromised password or session, temporarily suspend the affected account before removing its factor.
2. Use the installation-side GoTrue admin SDK with independent operator credentials. List factors for the verified UUID with `auth.admin.mfa.listFactors({ userId })`, then delete only the identified lost factor with `auth.admin.mfa.deleteFactor({ userId, id })`. Keep the credentials and full provider responses inside the private operator process. Do not copy secrets into a command argument, shared log or chat.
3. Use the installation's rehearsed provider session-revocation and password-recovery procedure for the same account. Verify a previously issued AAL2 token cannot open protected portal reads after the factor is removed. If a password may be compromised, complete password and session recovery before restoring the account's activity.
4. Let the recovered account complete native sign-in and pair a replacement. Verify the new factor unlocks the portal. Confirm the old AAL2 session remains denied, the other operator is unaffected and the installation policy still reads `required`. Close the incident after recording those outcomes.

The existing portal Settings page pairs a first factor. Use a second independent privileged account and a separate operator recovery channel for resilience before enabling enforcement. Keep GoTrue TOTP available while the database policy enforces it. A missing provider transport is an operational failure and calls for restoration of that transport.

## Activate on an authorised installation

Activate only after the isolated native rehearsal passed and the current installation's backup, recovery channel and provider settings have been verified. In an approved change window, stage the Auth transport first, move the database to enrolment, confirm each active privileged account can sign in with a paired factor from a new session, then enable required mode. Verify the active installation again while the independent operator channel is still available. Run this separately for each Academy that uses enforcement.
