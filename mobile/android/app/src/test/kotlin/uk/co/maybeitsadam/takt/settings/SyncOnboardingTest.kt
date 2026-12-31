package uk.co.maybeitsadam.takt.settings

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SyncOnboardingTest {
    @Test fun `offered once to someone who has never signed in`() {
        assertTrue(shouldOfferSync(seen = false, signedIn = false, signedInBefore = false, launchedForSomething = false))
        assertFalse(shouldOfferSync(seen = true, signedIn = false, signedInBefore = false, launchedForSomething = false))
        assertFalse(shouldOfferSync(seen = false, signedIn = true, signedInBefore = false, launchedForSomething = false))
        assertFalse(shouldOfferSync(seen = false, signedIn = false, signedInBefore = true, launchedForSomething = false))
        assertFalse(shouldOfferSync(seen = false, signedIn = false, signedInBefore = false, launchedForSomething = true))
    }

    @Test fun `email has to look like one`() {
        for (bad in listOf("adam", "@example.com", "adam@", "a@b@c", "a dam@example.com")) {
            assertEquals("Enter an email address like name@example.com.", accountProblem(AccountMode.SIGN_IN, bad, "password1"))
        }
        assertNull(accountProblem(AccountMode.SIGN_IN, " adam@example.com ", "x"))
    }

    @Test fun `only a new password has a length rule`() {
        assertEquals("Use at least 8 characters for the password.", accountProblem(AccountMode.CREATE, "a@b.co", "1234567"))
        assertNull(accountProblem(AccountMode.CREATE, "a@b.co", "12345678"))
        assertNull(accountProblem(AccountMode.SIGN_IN, "a@b.co", "1234567"))
    }
}
