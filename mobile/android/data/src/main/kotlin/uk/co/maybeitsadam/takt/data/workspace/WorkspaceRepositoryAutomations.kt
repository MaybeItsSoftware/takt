package uk.co.maybeitsadam.takt.data.workspace

import java.time.Instant
import java.time.ZoneId

// Automations (docs/automations-plan.md): rules Takt runs itself. The Rust
// core decides and writes everything (`core/src/automations.rs`); this only
// runs its pass on the foreground engines' tick, as the Mac does on its own.

/**
 * Fires every automation whose time has come, each as its own undo step, and
 * turns off any that can no longer run. A read when nothing is due, so the
 * tick that finds nothing never takes the writer. Returns whether anything
 * changed.
 */
suspend fun WorkspaceRepository.reconcileAutomations(now: Instant = now(), zone: ZoneId = this.zone): Boolean =
    coreWrite { it.reconcileAutomations(now.toEpochMilli(), zone.id) }
