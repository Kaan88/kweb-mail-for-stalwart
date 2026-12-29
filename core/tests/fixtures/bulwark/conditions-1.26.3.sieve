/* @metadata:begin
{"version":2,"externalRulesChecked":true,"rules":[{"id":"c0","name":"Rule c0","enabled":true,"matchType":"all","conditions":[{"field":"from","comparator":"contains","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c1","name":"Rule c1","enabled":true,"matchType":"all","conditions":[{"field":"from","comparator":"contains","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c2","name":"Rule c2","enabled":true,"matchType":"all","conditions":[{"field":"from","comparator":"not_contains","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c3","name":"Rule c3","enabled":true,"matchType":"all","conditions":[{"field":"from","comparator":"not_contains","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c4","name":"Rule c4","enabled":true,"matchType":"all","conditions":[{"field":"from","comparator":"is","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c5","name":"Rule c5","enabled":true,"matchType":"all","conditions":[{"field":"from","comparator":"is","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c6","name":"Rule c6","enabled":true,"matchType":"all","conditions":[{"field":"from","comparator":"not_is","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c7","name":"Rule c7","enabled":true,"matchType":"all","conditions":[{"field":"from","comparator":"not_is","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c8","name":"Rule c8","enabled":true,"matchType":"all","conditions":[{"field":"from","comparator":"starts_with","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c9","name":"Rule c9","enabled":true,"matchType":"all","conditions":[{"field":"from","comparator":"starts_with","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c10","name":"Rule c10","enabled":true,"matchType":"all","conditions":[{"field":"from","comparator":"ends_with","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c11","name":"Rule c11","enabled":true,"matchType":"all","conditions":[{"field":"from","comparator":"ends_with","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c12","name":"Rule c12","enabled":true,"matchType":"all","conditions":[{"field":"from","comparator":"matches","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c13","name":"Rule c13","enabled":true,"matchType":"all","conditions":[{"field":"from","comparator":"matches","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c14","name":"Rule c14","enabled":true,"matchType":"all","conditions":[{"field":"from","comparator":"regex","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c15","name":"Rule c15","enabled":true,"matchType":"all","conditions":[{"field":"from","comparator":"regex","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c16","name":"Rule c16","enabled":true,"matchType":"all","conditions":[{"field":"from","comparator":"address_is","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c17","name":"Rule c17","enabled":true,"matchType":"all","conditions":[{"field":"from","comparator":"address_is","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c18","name":"Rule c18","enabled":true,"matchType":"all","conditions":[{"field":"from","comparator":"domain_is","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c19","name":"Rule c19","enabled":true,"matchType":"all","conditions":[{"field":"from","comparator":"domain_is","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c20","name":"Rule c20","enabled":true,"matchType":"all","conditions":[{"field":"to","comparator":"contains","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c21","name":"Rule c21","enabled":true,"matchType":"all","conditions":[{"field":"to","comparator":"contains","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c22","name":"Rule c22","enabled":true,"matchType":"all","conditions":[{"field":"to","comparator":"not_contains","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c23","name":"Rule c23","enabled":true,"matchType":"all","conditions":[{"field":"to","comparator":"not_contains","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c24","name":"Rule c24","enabled":true,"matchType":"all","conditions":[{"field":"to","comparator":"is","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c25","name":"Rule c25","enabled":true,"matchType":"all","conditions":[{"field":"to","comparator":"is","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c26","name":"Rule c26","enabled":true,"matchType":"all","conditions":[{"field":"to","comparator":"not_is","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c27","name":"Rule c27","enabled":true,"matchType":"all","conditions":[{"field":"to","comparator":"not_is","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c28","name":"Rule c28","enabled":true,"matchType":"all","conditions":[{"field":"to","comparator":"starts_with","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c29","name":"Rule c29","enabled":true,"matchType":"all","conditions":[{"field":"to","comparator":"starts_with","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c30","name":"Rule c30","enabled":true,"matchType":"all","conditions":[{"field":"to","comparator":"ends_with","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c31","name":"Rule c31","enabled":true,"matchType":"all","conditions":[{"field":"to","comparator":"ends_with","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c32","name":"Rule c32","enabled":true,"matchType":"all","conditions":[{"field":"to","comparator":"matches","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c33","name":"Rule c33","enabled":true,"matchType":"all","conditions":[{"field":"to","comparator":"matches","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c34","name":"Rule c34","enabled":true,"matchType":"all","conditions":[{"field":"to","comparator":"regex","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c35","name":"Rule c35","enabled":true,"matchType":"all","conditions":[{"field":"to","comparator":"regex","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c36","name":"Rule c36","enabled":true,"matchType":"all","conditions":[{"field":"to","comparator":"address_is","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c37","name":"Rule c37","enabled":true,"matchType":"all","conditions":[{"field":"to","comparator":"address_is","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c38","name":"Rule c38","enabled":true,"matchType":"all","conditions":[{"field":"to","comparator":"domain_is","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c39","name":"Rule c39","enabled":true,"matchType":"all","conditions":[{"field":"to","comparator":"domain_is","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c40","name":"Rule c40","enabled":true,"matchType":"all","conditions":[{"field":"cc","comparator":"contains","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c41","name":"Rule c41","enabled":true,"matchType":"all","conditions":[{"field":"cc","comparator":"contains","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c42","name":"Rule c42","enabled":true,"matchType":"all","conditions":[{"field":"cc","comparator":"not_contains","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c43","name":"Rule c43","enabled":true,"matchType":"all","conditions":[{"field":"cc","comparator":"not_contains","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c44","name":"Rule c44","enabled":true,"matchType":"all","conditions":[{"field":"cc","comparator":"is","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c45","name":"Rule c45","enabled":true,"matchType":"all","conditions":[{"field":"cc","comparator":"is","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c46","name":"Rule c46","enabled":true,"matchType":"all","conditions":[{"field":"cc","comparator":"not_is","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c47","name":"Rule c47","enabled":true,"matchType":"all","conditions":[{"field":"cc","comparator":"not_is","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c48","name":"Rule c48","enabled":true,"matchType":"all","conditions":[{"field":"cc","comparator":"starts_with","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c49","name":"Rule c49","enabled":true,"matchType":"all","conditions":[{"field":"cc","comparator":"starts_with","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c50","name":"Rule c50","enabled":true,"matchType":"all","conditions":[{"field":"cc","comparator":"ends_with","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c51","name":"Rule c51","enabled":true,"matchType":"all","conditions":[{"field":"cc","comparator":"ends_with","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c52","name":"Rule c52","enabled":true,"matchType":"all","conditions":[{"field":"cc","comparator":"matches","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c53","name":"Rule c53","enabled":true,"matchType":"all","conditions":[{"field":"cc","comparator":"matches","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c54","name":"Rule c54","enabled":true,"matchType":"all","conditions":[{"field":"cc","comparator":"regex","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c55","name":"Rule c55","enabled":true,"matchType":"all","conditions":[{"field":"cc","comparator":"regex","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c56","name":"Rule c56","enabled":true,"matchType":"all","conditions":[{"field":"cc","comparator":"address_is","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c57","name":"Rule c57","enabled":true,"matchType":"all","conditions":[{"field":"cc","comparator":"address_is","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c58","name":"Rule c58","enabled":true,"matchType":"all","conditions":[{"field":"cc","comparator":"domain_is","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c59","name":"Rule c59","enabled":true,"matchType":"all","conditions":[{"field":"cc","comparator":"domain_is","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c60","name":"Rule c60","enabled":true,"matchType":"all","conditions":[{"field":"subject","comparator":"contains","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c61","name":"Rule c61","enabled":true,"matchType":"all","conditions":[{"field":"subject","comparator":"contains","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c62","name":"Rule c62","enabled":true,"matchType":"all","conditions":[{"field":"subject","comparator":"not_contains","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c63","name":"Rule c63","enabled":true,"matchType":"all","conditions":[{"field":"subject","comparator":"not_contains","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c64","name":"Rule c64","enabled":true,"matchType":"all","conditions":[{"field":"subject","comparator":"is","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c65","name":"Rule c65","enabled":true,"matchType":"all","conditions":[{"field":"subject","comparator":"is","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c66","name":"Rule c66","enabled":true,"matchType":"all","conditions":[{"field":"subject","comparator":"not_is","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c67","name":"Rule c67","enabled":true,"matchType":"all","conditions":[{"field":"subject","comparator":"not_is","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c68","name":"Rule c68","enabled":true,"matchType":"all","conditions":[{"field":"subject","comparator":"starts_with","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c69","name":"Rule c69","enabled":true,"matchType":"all","conditions":[{"field":"subject","comparator":"starts_with","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c70","name":"Rule c70","enabled":true,"matchType":"all","conditions":[{"field":"subject","comparator":"ends_with","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c71","name":"Rule c71","enabled":true,"matchType":"all","conditions":[{"field":"subject","comparator":"ends_with","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c72","name":"Rule c72","enabled":true,"matchType":"all","conditions":[{"field":"subject","comparator":"matches","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c73","name":"Rule c73","enabled":true,"matchType":"all","conditions":[{"field":"subject","comparator":"matches","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c74","name":"Rule c74","enabled":true,"matchType":"all","conditions":[{"field":"subject","comparator":"regex","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c75","name":"Rule c75","enabled":true,"matchType":"all","conditions":[{"field":"subject","comparator":"regex","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c76","name":"Rule c76","enabled":true,"matchType":"all","conditions":[{"field":"subject","comparator":"address_is","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c77","name":"Rule c77","enabled":true,"matchType":"all","conditions":[{"field":"subject","comparator":"address_is","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c78","name":"Rule c78","enabled":true,"matchType":"all","conditions":[{"field":"subject","comparator":"domain_is","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c79","name":"Rule c79","enabled":true,"matchType":"all","conditions":[{"field":"subject","comparator":"domain_is","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c80","name":"Rule c80","enabled":true,"matchType":"all","conditions":[{"field":"header","comparator":"contains","value":"a \"quoted\" \\ value","headerName":"X-Custom"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c81","name":"Rule c81","enabled":true,"matchType":"all","conditions":[{"field":"header","comparator":"contains","value":["one","two*"],"headerName":"X-Custom"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c82","name":"Rule c82","enabled":true,"matchType":"all","conditions":[{"field":"header","comparator":"not_contains","value":"a \"quoted\" \\ value","headerName":"X-Custom"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c83","name":"Rule c83","enabled":true,"matchType":"all","conditions":[{"field":"header","comparator":"not_contains","value":["one","two*"],"headerName":"X-Custom"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c84","name":"Rule c84","enabled":true,"matchType":"all","conditions":[{"field":"header","comparator":"is","value":"a \"quoted\" \\ value","headerName":"X-Custom"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c85","name":"Rule c85","enabled":true,"matchType":"all","conditions":[{"field":"header","comparator":"is","value":["one","two*"],"headerName":"X-Custom"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c86","name":"Rule c86","enabled":true,"matchType":"all","conditions":[{"field":"header","comparator":"not_is","value":"a \"quoted\" \\ value","headerName":"X-Custom"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c87","name":"Rule c87","enabled":true,"matchType":"all","conditions":[{"field":"header","comparator":"not_is","value":["one","two*"],"headerName":"X-Custom"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c88","name":"Rule c88","enabled":true,"matchType":"all","conditions":[{"field":"header","comparator":"starts_with","value":"a \"quoted\" \\ value","headerName":"X-Custom"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c89","name":"Rule c89","enabled":true,"matchType":"all","conditions":[{"field":"header","comparator":"starts_with","value":["one","two*"],"headerName":"X-Custom"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c90","name":"Rule c90","enabled":true,"matchType":"all","conditions":[{"field":"header","comparator":"ends_with","value":"a \"quoted\" \\ value","headerName":"X-Custom"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c91","name":"Rule c91","enabled":true,"matchType":"all","conditions":[{"field":"header","comparator":"ends_with","value":["one","two*"],"headerName":"X-Custom"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c92","name":"Rule c92","enabled":true,"matchType":"all","conditions":[{"field":"header","comparator":"matches","value":"a \"quoted\" \\ value","headerName":"X-Custom"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c93","name":"Rule c93","enabled":true,"matchType":"all","conditions":[{"field":"header","comparator":"matches","value":["one","two*"],"headerName":"X-Custom"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c94","name":"Rule c94","enabled":true,"matchType":"all","conditions":[{"field":"header","comparator":"regex","value":"a \"quoted\" \\ value","headerName":"X-Custom"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c95","name":"Rule c95","enabled":true,"matchType":"all","conditions":[{"field":"header","comparator":"regex","value":["one","two*"],"headerName":"X-Custom"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c96","name":"Rule c96","enabled":true,"matchType":"all","conditions":[{"field":"header","comparator":"address_is","value":"a \"quoted\" \\ value","headerName":"X-Custom"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c97","name":"Rule c97","enabled":true,"matchType":"all","conditions":[{"field":"header","comparator":"address_is","value":["one","two*"],"headerName":"X-Custom"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c98","name":"Rule c98","enabled":true,"matchType":"all","conditions":[{"field":"header","comparator":"domain_is","value":"a \"quoted\" \\ value","headerName":"X-Custom"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c99","name":"Rule c99","enabled":true,"matchType":"all","conditions":[{"field":"header","comparator":"domain_is","value":["one","two*"],"headerName":"X-Custom"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c100","name":"Rule c100","enabled":true,"matchType":"all","conditions":[{"field":"body","comparator":"contains","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c101","name":"Rule c101","enabled":true,"matchType":"all","conditions":[{"field":"body","comparator":"contains","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c102","name":"Rule c102","enabled":true,"matchType":"all","conditions":[{"field":"body","comparator":"not_contains","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c103","name":"Rule c103","enabled":true,"matchType":"all","conditions":[{"field":"body","comparator":"not_contains","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c104","name":"Rule c104","enabled":true,"matchType":"all","conditions":[{"field":"body","comparator":"is","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c105","name":"Rule c105","enabled":true,"matchType":"all","conditions":[{"field":"body","comparator":"is","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c106","name":"Rule c106","enabled":true,"matchType":"all","conditions":[{"field":"body","comparator":"not_is","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c107","name":"Rule c107","enabled":true,"matchType":"all","conditions":[{"field":"body","comparator":"not_is","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c108","name":"Rule c108","enabled":true,"matchType":"all","conditions":[{"field":"body","comparator":"starts_with","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c109","name":"Rule c109","enabled":true,"matchType":"all","conditions":[{"field":"body","comparator":"starts_with","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c110","name":"Rule c110","enabled":true,"matchType":"all","conditions":[{"field":"body","comparator":"ends_with","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c111","name":"Rule c111","enabled":true,"matchType":"all","conditions":[{"field":"body","comparator":"ends_with","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c112","name":"Rule c112","enabled":true,"matchType":"all","conditions":[{"field":"body","comparator":"matches","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c113","name":"Rule c113","enabled":true,"matchType":"all","conditions":[{"field":"body","comparator":"matches","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c114","name":"Rule c114","enabled":true,"matchType":"all","conditions":[{"field":"body","comparator":"regex","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c115","name":"Rule c115","enabled":true,"matchType":"all","conditions":[{"field":"body","comparator":"regex","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c116","name":"Rule c116","enabled":true,"matchType":"all","conditions":[{"field":"body","comparator":"address_is","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c117","name":"Rule c117","enabled":true,"matchType":"all","conditions":[{"field":"body","comparator":"address_is","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c118","name":"Rule c118","enabled":true,"matchType":"all","conditions":[{"field":"body","comparator":"domain_is","value":"a \"quoted\" \\ value"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c119","name":"Rule c119","enabled":true,"matchType":"all","conditions":[{"field":"body","comparator":"domain_is","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c120","name":"Rule c120","enabled":true,"matchType":"all","conditions":[{"field":"size","comparator":"greater_than","value":"10M"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c121","name":"Rule c121","enabled":true,"matchType":"all","conditions":[{"field":"size","comparator":"less_than","value":"not a size"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c122","name":"Rule c122","enabled":true,"matchType":"all","conditions":[{"field":"attachment","comparator":"has_any","value":""}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c123","name":"Rule c123","enabled":true,"matchType":"all","conditions":[{"field":"attachment","comparator":"has_type","value":[".pdf","*.xml"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c124","name":"Rule c124","enabled":true,"matchType":"all","conditions":[{"field":"delivered_to","comparator":"address_is","value":"me@example.com"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c125","name":"Rule c125","enabled":true,"matchType":"all","conditions":[{"field":"delivered_to","comparator":"domain_is","value":"example.com"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c126","name":"Rule c126","enabled":true,"matchType":"all","conditions":[{"field":"delivered_to","comparator":"contains","value":"me"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c127","name":"Rule c127","enabled":true,"matchType":"all","conditions":[{"field":"all","comparator":"any","value":""}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c128","name":"Rule c128","enabled":true,"matchType":"all","conditions":[{"field":"header","comparator":"contains","value":"x"}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c129","name":"Rule c129","enabled":true,"matchType":"all","conditions":[{"field":"from","comparator":"address_contains","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c130","name":"Rule c130","enabled":true,"matchType":"all","conditions":[{"field":"to","comparator":"address_contains","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c131","name":"Rule c131","enabled":true,"matchType":"all","conditions":[{"field":"cc","comparator":"address_contains","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false},{"id":"c132","name":"Rule c132","enabled":true,"matchType":"all","conditions":[{"field":"subject","comparator":"address_contains","value":["one","two*"]}],"actions":[{"type":"mark_read"}],"stopProcessing":false}]}
@metadata:end */

require ["body", "envelope", "imap4flags", "mime", "regex"];

# Rule: Rule c0
if header :contains "From" "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c1
if header :contains "From" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c2
if not header :contains "From" "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c3
if not header :contains "From" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c4
if header :is "From" "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c5
if header :is "From" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c6
if not header :is "From" "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c7
if not header :is "From" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c8
if header :matches "From" "a \"quoted\" \\\\ value*" {
    addflag "\\Seen";
}

# Rule: Rule c9
if header :matches "From" ["one*", "two\\**"] {
    addflag "\\Seen";
}

# Rule: Rule c10
if header :matches "From" "*a \"quoted\" \\\\ value" {
    addflag "\\Seen";
}

# Rule: Rule c11
if header :matches "From" ["*one", "*two\\*"] {
    addflag "\\Seen";
}

# Rule: Rule c12
if header :matches "From" "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c13
if header :matches "From" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c14
if header :regex "From" "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c15
if header :regex "From" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c16
if address :is "From" "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c17
if address :is "From" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c18
if address :domain :is "From" "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c19
if address :domain :is "From" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c20
if header :contains "To" "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c21
if header :contains "To" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c22
if not header :contains "To" "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c23
if not header :contains "To" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c24
if header :is "To" "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c25
if header :is "To" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c26
if not header :is "To" "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c27
if not header :is "To" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c28
if header :matches "To" "a \"quoted\" \\\\ value*" {
    addflag "\\Seen";
}

# Rule: Rule c29
if header :matches "To" ["one*", "two\\**"] {
    addflag "\\Seen";
}

# Rule: Rule c30
if header :matches "To" "*a \"quoted\" \\\\ value" {
    addflag "\\Seen";
}

# Rule: Rule c31
if header :matches "To" ["*one", "*two\\*"] {
    addflag "\\Seen";
}

# Rule: Rule c32
if header :matches "To" "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c33
if header :matches "To" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c34
if header :regex "To" "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c35
if header :regex "To" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c36
if address :is "To" "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c37
if address :is "To" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c38
if address :domain :is "To" "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c39
if address :domain :is "To" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c40
if header :contains "Cc" "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c41
if header :contains "Cc" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c42
if not header :contains "Cc" "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c43
if not header :contains "Cc" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c44
if header :is "Cc" "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c45
if header :is "Cc" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c46
if not header :is "Cc" "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c47
if not header :is "Cc" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c48
if header :matches "Cc" "a \"quoted\" \\\\ value*" {
    addflag "\\Seen";
}

# Rule: Rule c49
if header :matches "Cc" ["one*", "two\\**"] {
    addflag "\\Seen";
}

# Rule: Rule c50
if header :matches "Cc" "*a \"quoted\" \\\\ value" {
    addflag "\\Seen";
}

# Rule: Rule c51
if header :matches "Cc" ["*one", "*two\\*"] {
    addflag "\\Seen";
}

# Rule: Rule c52
if header :matches "Cc" "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c53
if header :matches "Cc" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c54
if header :regex "Cc" "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c55
if header :regex "Cc" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c56
if address :is "Cc" "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c57
if address :is "Cc" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c58
if address :domain :is "Cc" "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c59
if address :domain :is "Cc" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c60
if header :contains "Subject" "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c61
if header :contains "Subject" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c62
if not header :contains "Subject" "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c63
if not header :contains "Subject" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c64
if header :is "Subject" "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c65
if header :is "Subject" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c66
if not header :is "Subject" "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c67
if not header :is "Subject" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c68
if header :matches "Subject" "a \"quoted\" \\\\ value*" {
    addflag "\\Seen";
}

# Rule: Rule c69
if header :matches "Subject" ["one*", "two\\**"] {
    addflag "\\Seen";
}

# Rule: Rule c70
if header :matches "Subject" "*a \"quoted\" \\\\ value" {
    addflag "\\Seen";
}

# Rule: Rule c71
if header :matches "Subject" ["*one", "*two\\*"] {
    addflag "\\Seen";
}

# Rule: Rule c72
if header :matches "Subject" "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c73
if header :matches "Subject" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c74
if header :regex "Subject" "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c75
if header :regex "Subject" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c76
if header :contains "Subject" "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c77
if header :contains "Subject" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c78
if header :contains "Subject" "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c79
if header :contains "Subject" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c80
if header :contains "X-Custom" "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c81
if header :contains "X-Custom" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c82
if not header :contains "X-Custom" "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c83
if not header :contains "X-Custom" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c84
if header :is "X-Custom" "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c85
if header :is "X-Custom" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c86
if not header :is "X-Custom" "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c87
if not header :is "X-Custom" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c88
if header :matches "X-Custom" "a \"quoted\" \\\\ value*" {
    addflag "\\Seen";
}

# Rule: Rule c89
if header :matches "X-Custom" ["one*", "two\\**"] {
    addflag "\\Seen";
}

# Rule: Rule c90
if header :matches "X-Custom" "*a \"quoted\" \\\\ value" {
    addflag "\\Seen";
}

# Rule: Rule c91
if header :matches "X-Custom" ["*one", "*two\\*"] {
    addflag "\\Seen";
}

# Rule: Rule c92
if header :matches "X-Custom" "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c93
if header :matches "X-Custom" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c94
if header :regex "X-Custom" "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c95
if header :regex "X-Custom" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c96
if header :contains "X-Custom" "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c97
if header :contains "X-Custom" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c98
if header :contains "X-Custom" "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c99
if header :contains "X-Custom" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c100
if body :contains "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c101
if body :contains ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c102
if not body :contains "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c103
if not body :contains ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c104
if body :is "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c105
if body :is ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c106
if not body :is "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c107
if not body :is ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c108
if body :matches "a \"quoted\" \\\\ value*" {
    addflag "\\Seen";
}

# Rule: Rule c109
if body :matches ["one*", "two\\**"] {
    addflag "\\Seen";
}

# Rule: Rule c110
if body :matches "*a \"quoted\" \\\\ value" {
    addflag "\\Seen";
}

# Rule: Rule c111
if body :matches ["*one", "*two\\*"] {
    addflag "\\Seen";
}

# Rule: Rule c112
if body :matches "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c113
if body :matches ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c114
if body :regex "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c115
if body :regex ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c116
if body :contains "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c117
if body :contains ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c118
if body :contains "a \"quoted\" \\ value" {
    addflag "\\Seen";
}

# Rule: Rule c119
if body :contains ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c120
if size :over 10M {
    addflag "\\Seen";
}

# Rule: Rule c121
if size :under 0 {
    addflag "\\Seen";
}

# Rule: Rule c122
if header :mime :anychild :contains "Content-Disposition" "attachment" {
    addflag "\\Seen";
}

# Rule: Rule c123
if header :mime :anychild :matches ["Content-Disposition", "Content-Type"] ["*.pdf*", "*.xml*"] {
    addflag "\\Seen";
}

# Rule: Rule c124
if envelope :is "to" "me@example.com" {
    addflag "\\Seen";
}

# Rule: Rule c125
if envelope :domain :is "to" "example.com" {
    addflag "\\Seen";
}

# Rule: Rule c126
if envelope :contains "to" "me" {
    addflag "\\Seen";
}

# Rule: Rule c127
if true {
    addflag "\\Seen";
}

# Rule: Rule c128
if header :contains "X-Unknown" "x" {
    addflag "\\Seen";
}

# Rule: Rule c129
if address :contains "From" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c130
if address :contains "To" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c131
if address :contains "Cc" ["one", "two*"] {
    addflag "\\Seen";
}

# Rule: Rule c132
if header :contains "Subject" ["one", "two*"] {
    addflag "\\Seen";
}
