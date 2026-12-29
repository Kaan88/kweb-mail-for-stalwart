/* @metadata:begin
{"version":2,"externalRulesChecked":true,"rules":[{"id":"a0","name":"Rule a0","enabled":true,"matchType":"all","conditions":[{"field":"from","comparator":"contains","value":"x"}],"actions":[{"type":"move","value":"Inbox/News \"x\"","mailboxId":"m1"}],"stopProcessing":true},{"id":"a1","name":"Rule a1","enabled":true,"matchType":"all","conditions":[{"field":"from","comparator":"contains","value":"x"}],"actions":[{"type":"copy","value":"Archive"}],"stopProcessing":false},{"id":"a2","name":"Rule a2","enabled":true,"matchType":"all","conditions":[{"field":"from","comparator":"contains","value":"x"}],"actions":[{"type":"forward","value":"a@example.com","keepCopy":true}],"stopProcessing":true},{"id":"a3","name":"Rule a3","enabled":true,"matchType":"all","conditions":[{"field":"from","comparator":"contains","value":"x"}],"actions":[{"type":"forward","value":"b@example.com"}],"stopProcessing":false},{"id":"a4","name":"Rule a4","enabled":true,"matchType":"all","conditions":[{"field":"from","comparator":"contains","value":"x"}],"actions":[{"type":"mark_read"}],"stopProcessing":true},{"id":"a5","name":"Rule a5","enabled":true,"matchType":"all","conditions":[{"field":"from","comparator":"contains","value":"x"}],"actions":[{"type":"star"}],"stopProcessing":false},{"id":"a6","name":"Rule a6","enabled":true,"matchType":"all","conditions":[{"field":"from","comparator":"contains","value":"x"}],"actions":[{"type":"add_label","value":"red"}],"stopProcessing":true},{"id":"a7","name":"Rule a7","enabled":true,"matchType":"all","conditions":[{"field":"from","comparator":"contains","value":"x"}],"actions":[{"type":"discard"}],"stopProcessing":false},{"id":"a8","name":"Rule a8","enabled":true,"matchType":"all","conditions":[{"field":"from","comparator":"contains","value":"x"}],"actions":[{"type":"reject","value":"No \"thanks\""}],"stopProcessing":true},{"id":"a9","name":"Rule a9","enabled":true,"matchType":"all","conditions":[{"field":"from","comparator":"contains","value":"x"}],"actions":[{"type":"keep"}],"stopProcessing":false},{"id":"a10","name":"Rule a10","enabled":true,"matchType":"all","conditions":[{"field":"from","comparator":"contains","value":"x"}],"actions":[{"type":"stop"}],"stopProcessing":true},{"id":"multi","name":"Multi\nline  name *\/","enabled":true,"matchType":"any","conditions":[{"field":"from","comparator":"contains","value":"a \"quoted\" \\ value"},{"field":"from","comparator":"contains","value":["one","two*"]},{"field":"from","comparator":"not_contains","value":"a \"quoted\" \\ value"}],"actions":[{"type":"move","value":"Inbox/News \"x\"","mailboxId":"m1"},{"type":"copy","value":"Archive"},{"type":"forward","value":"a@example.com","keepCopy":true},{"type":"forward","value":"b@example.com"},{"type":"mark_read"},{"type":"star"},{"type":"add_label","value":"red"},{"type":"discard"},{"type":"reject","value":"No \"thanks\""},{"type":"keep"},{"type":"stop"}],"stopProcessing":false},{"id":"spam","name":"Rule spam","enabled":true,"matchType":"all","conditions":[{"field":"from","comparator":"is","value":"y"}],"actions":[{"type":"move","value":"X"}],"stopProcessing":false,"includeSpam":true},{"id":"period","name":"Rule period","enabled":true,"matchType":"all","conditions":[{"field":"subject","comparator":"contains","value":"z"}],"actions":[{"type":"forward","value":"c@example.com"}],"stopProcessing":false,"activeFrom":"2026-01-01T00:00:00Z","activeUntil":"2026-02-01T00:00:00Z"},{"id":"off","name":"Rule off","enabled":false,"matchType":"all","conditions":[{"field":"subject","comparator":"contains","value":"z"}],"actions":[{"type":"discard"}],"stopProcessing":false}]}
@metadata:end */

require ["comparator-i;ascii-numeric", "copy", "date", "fileinto", "imap4flags", "mailbox", "mailboxid", "reject", "relational", "spamtestplus"];

# Rule: Rule a0
if allof(header :contains "From" "x", not spamtest :percent :value "ge" :comparator "i;ascii-numeric" "50") {
    fileinto :mailboxid "m1" "Inbox/News \"x\"";
    stop;
}

# Rule: Rule a1
if allof(header :contains "From" "x", not spamtest :percent :value "ge" :comparator "i;ascii-numeric" "50") {
    fileinto :copy "Archive";
}

# Rule: Rule a2
if header :contains "From" "x" {
    redirect :copy "a@example.com";
    stop;
}

# Rule: Rule a3
if header :contains "From" "x" {
    redirect "b@example.com";
}

# Rule: Rule a4
if header :contains "From" "x" {
    addflag "\\Seen";
    stop;
}

# Rule: Rule a5
if header :contains "From" "x" {
    addflag "\\Flagged";
}

# Rule: Rule a6
if header :contains "From" "x" {
    addflag "$label:red";
    stop;
}

# Rule: Rule a7
if header :contains "From" "x" {
    discard;
}

# Rule: Rule a8
if header :contains "From" "x" {
    reject "No \"thanks\"";
    stop;
}

# Rule: Rule a9
if header :contains "From" "x" {
    fileinto "INBOX";
}

# Rule: Rule a10
if header :contains "From" "x" {
    stop;
}

# Rule: Multi line name */
if allof(anyof(header :contains "From" "a \"quoted\" \\ value", header :contains "From" ["one", "two*"], not header :contains "From" "a \"quoted\" \\ value"), not spamtest :percent :value "ge" :comparator "i;ascii-numeric" "50") {
    addflag "\\Seen";
    addflag "\\Flagged";
    addflag "$label:red";
    fileinto :mailboxid "m1" "Inbox/News \"x\"";
    fileinto :copy "Archive";
    redirect :copy "a@example.com";
    redirect "b@example.com";
    discard;
    reject "No \"thanks\"";
    fileinto "INBOX";
    stop;
}

# Rule: Rule spam
if header :is "From" "y" {
    fileinto "X";
}

# Rule: Rule period
if allof(anyof(currentdate :zone "+0000" :value "gt" "date" "2026-01-01", allof(currentdate :zone "+0000" :is "date" "2026-01-01", currentdate :zone "+0000" :value "ge" "time" "00:00:00")), anyof(currentdate :zone "+0000" :value "lt" "date" "2026-02-01", allof(currentdate :zone "+0000" :is "date" "2026-02-01", currentdate :zone "+0000" :value "le" "time" "00:00:00")), header :contains "Subject" "z") {
    redirect "c@example.com";
}
