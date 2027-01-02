CREATE DATABASE auth;
CREATE ROLE supabase_auth_admin LOGIN SUPERUSER PASSWORD 'takt';
\c auth
CREATE SCHEMA auth AUTHORIZATION supabase_auth_admin;
ALTER ROLE supabase_auth_admin SET search_path = auth;
