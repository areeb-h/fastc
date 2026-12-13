# Parameter escape candidates

Classify direct whole-body parameter returns, syntactically unused parameters and unproven uses. This is a candidate classifier, not an escape proof. No argument evaluation, cleanup, aliasing or lifetime obligations may be removed based on it alone. Forwarding, captures and aggregates remain unproven. Existing lowering unchanged. Local validation pending. ADR 0067 (proposed) would replace this classifier with proved parameter modes in its slice O2.
