-- v42_task_times: a task done several times over, "×3".
--
-- `task_metadata.timesTarget` is how many times the task is done before it
-- counts as done: NULL (or 1) is once, as every task was before. A plain
-- task's `timesDone` counts the completions toward it; the completion that
-- reaches the target completes the task and puts the count back to 0, so a
-- reopened or recurring task starts again from none.
--
-- On a daily, the target is per day: `daily_contributions.timesDone` counts
-- the day's ticks, and the day is complete (`completedAt`) on the tick that
-- reaches it.
--
-- A client from before this drops the columns on pull and completes the
-- task, or the day, on the first tick.
-- Written for the Rust core; the journal and outbox triggers are reinstalled after it.
ALTER TABLE "task_metadata" ADD COLUMN "timesTarget" INTEGER;
-- statement
ALTER TABLE "task_metadata" ADD COLUMN "timesDone" INTEGER NOT NULL DEFAULT 0;
-- statement
ALTER TABLE "daily_contributions" ADD COLUMN "timesDone" INTEGER NOT NULL DEFAULT 0;
