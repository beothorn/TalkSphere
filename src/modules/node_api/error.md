# Node API errors

`Code` is a failure code with its wire spelling (`wire()`): the peer codes `invalid_request`, `unsupported`,
`not_available`, `not_authorized`, `terms_changed`, `price_rejected`, `insufficient_credits`, `resource_limit`,
`conflict` and `internal_error`, plus the API's own `unknown_operation`, `unsupported_version`, `invalid_handle`,
`cancelled` and `outcome_unknown`.

`ApiError` pairs a code with a fixed message that never contains client, peer or secret data. `ApiError::new(code,
message)` and `ApiError::invalid(message)` build one; `ApiError::from_peer(failure)` maps a peer failure code, with the
peer-specific unavailability codes reported as `not_available`.
