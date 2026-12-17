-- PostgreSQL account the XtraPool administration service uses to suspend and resume the
-- payments, and for nothing else.
--
-- What it can do: read Miningcore's payout control (state, history, open batches) and
-- call its operator function set_paused(). It cannot read or write any other table,
-- cannot close a batch (reconcile_batch), and is not the account Miningcore runs with:
-- Miningcore refuses to start if its own account could change this switch.
--
-- Run as a PostgreSQL administrator, connected to the Miningcore database, once the
-- payout control of the fork is installed:
--   sudo -u postgres psql -X -d miningcore -v ON_ERROR_STOP=1 \
--        -v role_password='LONG_RANDOM_PASSWORD' -f admin_payout_role.sql
-- It can be run again: it only resets the password and the rights.

\if :{?role_password}
\else
  \echo 'Missing: -v role_password=...'
  \quit
\endif

SELECT NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'xtrapool_admin_pay') AS create_role \gset
\if :create_role
  CREATE ROLE xtrapool_admin_pay LOGIN;
\endif

ALTER ROLE xtrapool_admin_pay
  WITH LOGIN NOINHERIT NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS
  CONNECTION LIMIT 2
  PASSWORD :'role_password';

ALTER ROLE xtrapool_admin_pay SET statement_timeout = '5s';

SELECT current_database() AS dbname \gset
GRANT CONNECT ON DATABASE :"dbname" TO xtrapool_admin_pay;

REVOKE ALL ON ALL TABLES IN SCHEMA public FROM xtrapool_admin_pay;
GRANT USAGE ON SCHEMA miningcore_payout_control TO xtrapool_admin_pay;
GRANT SELECT ON ALL TABLES IN SCHEMA miningcore_payout_control TO xtrapool_admin_pay;
GRANT EXECUTE ON FUNCTION miningcore_payout_control.set_paused(boolean, bigint, text)
  TO xtrapool_admin_pay;
