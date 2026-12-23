package io.github.playertwo1.promptlens.ui.swarm

import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.swarm.SwarmMode
import io.github.playertwo1.promptlens.swarm.SwarmPlan
import io.github.playertwo1.promptlens.swarm.SwarmRole

@get:StringRes
val SwarmMode.label: Int
    get() = when (this) {
        SwarmMode.Parallel -> R.string.swarm_mode_parallel
        SwarmMode.Boost -> R.string.swarm_mode_boost
        SwarmMode.Teamwork -> R.string.swarm_mode_teamwork
        SwarmMode.Debate -> R.string.swarm_mode_debate
    }

/** Nome do plano na tela: a rotina usa o motor paralelo, mas roda em sequência. */
@get:StringRes
val SwarmPlan.label: Int
    get() = if (routine != null) R.string.swarm_routine_pilot_title else mode.label

@get:DrawableRes
val SwarmMode.icon: Int
    get() = when (this) {
        SwarmMode.Parallel -> R.drawable.ic_grid
        SwarmMode.Boost -> R.drawable.ic_bolt
        SwarmMode.Teamwork -> R.drawable.ic_check
        SwarmMode.Debate -> R.drawable.ic_nav_chat
    }

@get:StringRes
val SwarmRole.label: Int
    get() = when (this) {
        SwarmRole.Worker -> R.string.swarm_role_worker
        SwarmRole.Integrator -> R.string.swarm_role_integrator
        SwarmRole.Verifier -> R.string.swarm_role_verifier
        SwarmRole.Candidate -> R.string.swarm_role_candidate
        SwarmRole.Challenger -> R.string.swarm_role_challenger
        SwarmRole.Executor -> R.string.swarm_role_executor
        SwarmRole.Reviewer -> R.string.swarm_role_reviewer
        SwarmRole.Debater -> R.string.swarm_role_debater
        SwarmRole.Critic -> R.string.swarm_role_critic
        SwarmRole.Arbiter -> R.string.swarm_role_arbiter
    }
