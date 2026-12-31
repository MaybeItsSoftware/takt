package uk.co.maybeitsadam.takt.settings

/** The two things the account form can do. */
enum class AccountMode { CREATE, SIGN_IN }

/** The shortest password a new account takes, as the auth server has it. */
const val MIN_PASSWORD_LENGTH = 8

/**
 * What's wrong with the form, in words for the person, or null when it can be
 * sent. Only a new password has a length rule: an old one is the server's to judge.
 */
fun accountProblem(mode: AccountMode, email: String, password: String): String? {
    val address = email.trim()
    val at = address.indexOf('@')
    return when {
        address.isEmpty() -> "Enter your email."
        at < 1 || at != address.lastIndexOf('@') || at == address.lastIndex || address.any { it.isWhitespace() } ->
            "Enter an email address like name@example.com."
        password.isEmpty() -> "Enter your password."
        mode == AccountMode.CREATE && password.length < MIN_PASSWORD_LENGTH ->
            "Use at least $MIN_PASSWORD_LENGTH characters for the password."
        else -> null
    }
}

/**
 * Whether to show the first-run invitation to make an account: once, to someone
 * who has never signed in here, and not over a launch that came to do something else.
 */
fun shouldOfferSync(seen: Boolean, signedIn: Boolean, signedInBefore: Boolean, launchedForSomething: Boolean): Boolean =
    !seen && !signedIn && !signedInBefore && !launchedForSomething
