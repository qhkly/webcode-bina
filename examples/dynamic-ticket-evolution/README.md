# Dynamic ticket identity evolution

A minimal registration/lookup experiment using real short text inputs (1–15
UTF-8 bytes, encoded as `text:<hex>` at the CLI). No printed IDs are enumerated
in the declaration. v2 adds a default priority and a read operation without
changing the existing text domain or registration source.

The app_evolution integration test verifies duplicate registration, existing
ticket and value-node identities, upgrade rejection when domain configuration
or an existing operation binding changes, and default values for both old and
newly created tickets. Mutation by dynamic ID is not included in this pilot.
