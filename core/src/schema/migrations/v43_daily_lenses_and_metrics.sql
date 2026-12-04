-- v43_daily_lenses_and_metrics: Build vs Sustain progress lenses on dailies,
-- multi-horizon targets (daily/weekly/monthly/goal), and plugin metric sources.
--
-- A client from before this drops the columns on pull and continues ticking
-- dailies as before. Written for the Rust core; the journal and outbox triggers
-- are reinstalled after it.
ALTER TABLE "dailies" ADD COLUMN "lens" TEXT NOT NULL DEFAULT 'build';
-- statement
ALTER TABLE "dailies" ADD COLUMN "halfLifeHours" INTEGER;
-- statement
ALTER TABLE "dailies" ADD COLUMN "blockDays" INTEGER;
-- statement
ALTER TABLE "dailies" ADD COLUMN "blockTarget" INTEGER;
-- statement
ALTER TABLE "dailies" ADD COLUMN "metricUnit" TEXT;
-- statement
ALTER TABLE "dailies" ADD COLUMN "metricDailyTarget" REAL;
-- statement
ALTER TABLE "dailies" ADD COLUMN "metricWeeklyTarget" REAL;
-- statement
ALTER TABLE "dailies" ADD COLUMN "metricMonthlyTarget" REAL;
-- statement
ALTER TABLE "dailies" ADD COLUMN "metricGoal" REAL;
-- statement
ALTER TABLE "dailies" ADD COLUMN "metricSourceJSON" TEXT;
-- statement
ALTER TABLE "daily_contributions" ADD COLUMN "metricValue" REAL;
-- statement
ALTER TABLE "daily_contributions" ADD COLUMN "metricDelta" REAL;
-- statement
ALTER TABLE "daily_contributions" ADD COLUMN "note" TEXT;
