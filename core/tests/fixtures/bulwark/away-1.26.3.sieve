/* @metadata:begin
{"version":2,"externalRulesChecked":true,"rules":[{"id":"r","name":"Rule r","enabled":true,"matchType":"all","conditions":[{"field":"from","comparator":"contains","value":"x"}],"actions":[{"type":"move","value":"X"}],"stopProcessing":false}],"includeVacation":true,"vacationForward":{"enabled":true,"to":"fwd@example.com","keepCopy":false},"vacationAudience":{"only":"external","domains":["example.com","example.org"]}}
@metadata:end */

require ["comparator-i;ascii-numeric", "envelope", "fileinto", "include", "relational", "spamtestplus", "variables"];

# Vacation auto-reply
if not envelope :domain :is "from" ["example.com", "example.org"] {
    include :personal :optional "managed";
}

# Vacation forwarding
if not spamtest :percent :value "ge" :comparator "i;ascii-numeric" "50" {
    redirect "fwd@example.com";
    stop;
}

# Rule: Rule r
if allof(header :contains "From" "x", not spamtest :percent :value "ge" :comparator "i;ascii-numeric" "50") {
    fileinto "X";
}
