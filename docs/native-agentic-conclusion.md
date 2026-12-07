# Native agentic publication and conclusion

The native publication and conclusion stages have separate credentials and
trust boundaries. A publication credential authorizes only draft pull-request
creation. It must not grant approval, merge, direct branch publication, or a
conclusion-signing capability. A conclusion credential, when one is required,
must be minted separately for the narrow conclusion operation and must not be
derived from publication credentials. Neither stage copies, logs, or reads
secrets from the local environment or repository checkout.

The implementation now configures the application for `create-pull-request`
only. This keeps the publication boundary narrow and prevents a failed
conclusion stage from expanding the permissions available to publication.
For example, a 422 response because a token request asks for permissions that
the application does not grant is a boundary signal, not permission to widen
the application scope.

Verification must be based on independent, auditable evidence:

1. Publication is verified from the actual pull-request record: confirm that
   the expected repository and base branch are present, the head branch and
   commit match the run, and the pull request remains draft.
2. Review and conclusion records are verified separately. Confirm the actor,
   action, timestamp, and referenced run or revision from the repository's own
   audit surface rather than treating an internal tool response as proof.
3. Treat each check independently: a published draft does not prove that a
   conclusion token was minted or used, and a conclusion record does not prove
   publication.

Do not describe publication or conclusion as verified until these checks have
actually been run and their evidence recorded.
