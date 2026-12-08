-- Read-only PostgreSQL account for xtrapool-admin.
--
-- The service only counts pending blocks and reads balances (see src/ops.rs).
-- Run as a PostgreSQL superuser, connected to the Miningcore database:
--
--   sudo -u postgres psql -d miningcore -v ON_ERROR_STOP=1 \
--        -v role_password='CHOOSE_A_LONG_RANDOM_PASSWORD' \
--        -f admin_readonly_role.sql
--
-- Safe to run again: it only resets the password and the grants.

\if :{?role_password}
\else
  \echo 'Missing: -v role_password=...'
  \quit
\endif

SELECT NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'xtrapool_admin_ro') AS create_role \gset
\if :create_role
  CREATE ROLE xtrapool_admin_ro LOGIN;
\endif

ALTER ROLE xtrapool_admin_ro
  WITH LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS
  CONNECTION LIMIT 4
  PASSWORD :'role_password';

-- Every session of this role starts read-only.
ALTER ROLE xtrapool_admin_ro SET default_transaction_read_only = on;
ALTER ROLE xtrapool_admin_ro SET statement_timeout = '5s';

SELECT current_database() AS dbname \gset
GRANT CONNECT ON DATABASE :"dbname" TO xtrapool_admin_ro;
GRANT USAGE ON SCHEMA public TO xtrapool_admin_ro;

-- Start from nothing, then grant the two tables the service reads.
REVOKE ALL ON ALL TABLES IN SCHEMA public FROM xtrapool_admin_ro;
GRANT SELECT ON TABLE public.blocks, public.balances TO xtrapool_admin_ro;
