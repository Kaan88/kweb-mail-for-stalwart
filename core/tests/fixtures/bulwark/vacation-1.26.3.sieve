/* @metadata:begin
{"version":1,"externalRulesChecked":true,"rules":[{"id":"r","name":"Rule r","enabled":true,"matchType":"all","conditions":[{"field":"from","comparator":"contains","value":"x"}],"actions":[{"type":"move","value":"X"}],"stopProcessing":false}],"vacation":{"isEnabled":true,"subject":"Away \"now\"","textBody":"Back \\ soon"}}
@metadata:end */

require ["comparator-i;ascii-numeric", "fileinto", "relational", "spamtestplus", "vacation"];

# Vacation auto-reply
vacation :subject "Away \"now\"" "Back \\ soon";

# Rule: Rule r
if allof(header :contains "From" "x", not spamtest :percent :value "ge" :comparator "i;ascii-numeric" "50") {
    fileinto "X";
}
