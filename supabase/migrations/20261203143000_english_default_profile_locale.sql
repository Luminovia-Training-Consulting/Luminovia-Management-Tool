-- English is the default for new profiles and notification recipients.
-- Keep the explicit language preference of every existing account.
alter table public.profiles alter column locale set default 'en';
