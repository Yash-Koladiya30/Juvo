//! GBNF grammar that forces planner output to be Juvo action lines.
//! Key order is fixed here for the model's benefit; the parser accepts any.

pub const ACTION_LINES: &str = r#"
root      ::= line+
line      ::= ws action "\n"
action    ::= click | type | key | scroll | open | wait | say | done
click     ::= "{" q "act" q ":" q "click" q "," q "target" q ":" target why "}"
type      ::= "{" q "act" q ":" q "type" q ( "," q "target" q ":" target )? "," q "text" q ":" string why "}"
key       ::= "{" q "act" q ":" q "key" q "," q "keys" q ":" "[" string ( "," string ){0,4} "]" why "}"
scroll    ::= "{" q "act" q ":" q "scroll" q ( "," q "target" q ":" target )? "," q "direction" q ":" direction ( "," q "amount" q ":" smallint )? why "}"
open      ::= "{" q "act" q ":" q "open" q "," q "app" q ":" string why "}"
wait      ::= "{" q "act" q ":" q "wait" q "," q "until" q ":" until ( "," q "timeout_ms" q ":" int )? why "}"
say       ::= "{" q "act" q ":" q "say" q "," q "text" q ":" string "}"
done      ::= "{" q "act" q ":" q "done" q "," q "summary" q ":" string "}"
target    ::= "{" q "id" q ":" int "}" | "{" q "x" q ":" num "," q "y" q ":" num "}"
until     ::= "{" q "element" q ":" string "}" | "{" q "ms" q ":" int "}"
direction ::= q ( "up" | "down" | "left" | "right" ) q
why       ::= ( "," q "why" q ":" string )?
string    ::= q ( [^"\\\x00-\x1f] | "\\" ( ["\\/bfnrt] | "u" [0-9a-fA-F]{4} ) )* q
int       ::= [1-9] [0-9]{0,6}
smallint  ::= [1-9] | "1" [0-9] | "20"
num       ::= "-"? [0-9]{1,6} ( "." [0-9]{1,3} )?
q         ::= "\""
ws        ::= [ ]?
"#;
