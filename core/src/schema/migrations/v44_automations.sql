-- v44_automations: rules Takt runs itself (`automations.rs`,
-- docs/automations-plan.md).
--
-- `automations` is the user's work, journalled and synced: what triggers it
-- (`whenJSON`), what it does (`thenJSON`), once or every time (`mode`), and
-- whether it is on. `disabledReason` says why one turned itself off (a
-- target deleted, a one-off missed by more than a week); `allowLate` lets a
-- missed one-off fire once turned back on.
--
-- `automation_firings` records each time one fired, synced but not
-- journalled, like focus sessions: undoing what a firing did must not
-- delete the record of it, or the next pass would fire it again. Its id is
-- derived from the automation and the firing's key, so two devices that
-- fire the same thing write one row. No foreign key, so deleting an
-- automation and undoing the delete keeps what it had already done.
-- Written for the Rust core; the journal and outbox triggers are reinstalled after it.
CREATE TABLE "automations" ("id" TEXT PRIMARY KEY, "workspaceId" TEXT NOT NULL REFERENCES "workspaces"("id") ON DELETE CASCADE, "name" TEXT NOT NULL, "mode" TEXT NOT NULL, "whenJSON" TEXT NOT NULL, "thenJSON" TEXT NOT NULL, "enabled" INTEGER NOT NULL DEFAULT 1, "allowLate" INTEGER NOT NULL DEFAULT 0, "disabledReason" TEXT, "createdAt" DATETIME NOT NULL, "updatedAt" DATETIME NOT NULL);
-- statement
CREATE INDEX "automations_on_workspaceId" ON "automations"("workspaceId");
-- statement
CREATE TABLE "automation_firings" ("id" TEXT PRIMARY KEY, "automationId" TEXT NOT NULL, "firingKey" TEXT NOT NULL, "firedAt" DATETIME NOT NULL);
-- statement
CREATE INDEX "automation_firings_on_automationId" ON "automation_firings"("automationId");
