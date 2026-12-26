# EasyQuery

EasyQuery is a small language that reads like English. It is not AI: a sentence that follows the grammar below has one meaning, and any other sentence is an error.

## Read

```text
show all customers
show the first 10 orders
show the last order
show name and city from customers
count orders where paid is true
how many customers are there
```

`show`, `get`, `find`, `list` and `fetch` mean the same. `last` means most recently added.

## Filter

```text
find customers where city is "Sirsa"
find customers where age is greater than 18 and city is not "Hisar"
find customers where (city is "Sirsa" or city is "Hisar") and active is true
find customers where address.city is "Sirsa"
```

`and` is applied before `or`. Use parentheses to change that.

| Meaning | Write |
| --- | --- |
| Equal | `is`, `=`, `equals` |
| Not equal | `is not`, `!=` |
| Greater | `is greater than`, `is more than`, `is above`, `is over`, `is after`, `>` |
| At least | `is at least`, `>=` |
| Less | `is less than`, `is below`, `is under`, `is before`, `<` |
| At most | `is at most`, `<=` |
| Range, both ends included | `is between 18 and 30` |
| Part of a text, or an item in a list | `contains "ra"`, `does not contain "ra"` |
| Start or end of a text | `starts with "ra"`, `ends with "ul"` |
| One of several | `is one of ("Sirsa", "Hisar")` |
| No value | `is empty`, `is not empty`, `exists` |
| Opposite | `not city is "Sirsa"` |

`contains`, `starts with` and `ends with` ignore capital letters. `is` does not.

Values of different types are never equal, greater or less. A record without the field counts as empty, so `city is not "Hisar"` includes records that have no city.

## Sort and page

```text
show customers sorted by name
show orders sorted by total descending, name
show orders sorted by total limit 20 offset 40
```

Without a sort, records come in the order they were added, unless you chose their ids or a range of an index answers the query.

## Add

```text
add customer with name "Rahul" and city "Sirsa"
add customer with name "Rahul", address {city: "Sirsa", pin: 125055}, tags ["vip"]
add customer {name: "Rahul", city: "Sirsa"}
```

With an admin key, adding to a collection that does not exist creates it under its plural name.

## Update and delete

```text
update customer where id is "123" set status to "active" and visits to 5
update all customers set checked to true
delete customer where id is "123"
delete all customers
```

Changing everything needs the word `all`. The filter can also come after `set`.

## Values

| Type | Example |
| --- | --- |
| Text | `"Sirsa"` or `'Sirsa'` |
| Number | `42`, `-1.5` |
| True or false | `true`, `false` |
| Nothing | `null` |
| Date | `date "2026-01-31"`, `date "2026-01-31T18:30:00+05:30"` |
| List | `["a", "b"]` |
| Object | `{city: "Sirsa"}` |

For a field with type `date` in the schema, plain text such as `"2026-01-31"` works too. A time without a zone is UTC.

Inside text, write `\"` for a quote, `\\` for a backslash, `\n` for a new line and `\t` for a tab.

## Names

Keywords ignore capital letters. Field names do not. `customer`, `customers` and `Customers` reach the same collection, but an exact match wins.

Put a name in backticks if it looks like a keyword: `` show orders where `limit` is 5 ``.

## Parameters

Never paste what a visitor typed into a query. Use a placeholder and send the value separately:

```js
await db.query("show customers where name is :name", { name: input });
```

The value is never read as query text, so it cannot change what the query does.

## Grammar

`|` means or, `[ ]` optional, `{ }` repeated. Quoted words are keywords.

```ebnf
query      = [ "please" ] ( get | count | add | update | delete ) ;

get        = ( "show" | "get" | "find" | "list" | "fetch" ) [ "me" ] [ "the" ] [ "all" | "every" ] [ "the" ]
             [ ( "first" | "top" | "last" | "latest" | "newest" ) [ whole ] ]
             [ path { ( "," | "and" ) path } ( "from" | "of" ) [ "the" ] [ "all" | "every" ] ]
             name { where | sort | limit | offset } ;          (* each at most once *)
count      = ( "count" | "how" "many" ) [ "the" ] [ "all" ] name [ "are" "there" ] [ where ] ;
add        = ( "add" | "insert" | "create" ) [ "a" | "an" | "new" ] [ "new" ] name ( object | "with" changes ) ;
update     = "update" [ "the" ] [ "all" | "every" ] name [ where ] "set" changes [ where ] ;
delete     = ( "delete" | "remove" ) [ "the" ] [ "all" | "every" ] name [ where ] ;

changes    = change { ( "," [ "and" ] | "and" ) [ "set" ] change } ;
change     = path [ "=" | ":" | "to" | "is" | "as" ] value ;

sort       = ( "sorted" | "sort" | "ordered" | "order" ) "by" key { ( "," | "then" [ "by" ] ) key } ;
key        = path [ "ascending" | "asc" | "descending" | "desc" ] ;
limit      = "limit" [ "to" ] whole ;
offset     = ( "offset" | "skip" ) whole ;

where      = "where" or ;
or         = and { "or" and } ;
and        = condition { "and" condition } ;
condition  = "not" condition | "(" or ")" | path test ;
test       = ( "=" | "==" | "!=" | "<>" | ">" | ">=" | "<" | "<=" ) value
           | "exists" | "does" "not" "exist"
           | [ "does" "not" ] ( "contains" | "contain" | "includes" | "include" | "starts" | "start" | "begins" | "begin"
                              | "ends" | "end" | "equals" | "equal" ) [ "with" | "to" ] value
           | [ ( "is" | "are" | "was" ) [ "not" ] ] compare
           | ( "is" | "are" | "was" ) [ "not" ] ( "empty" | "missing" | [ "equal" "to" ] value ) ;
compare    = ( "greater" | "more" | "bigger" | "higher" | "larger" | "less" | "fewer" | "smaller" | "lower" )
             "than" [ "or" "equal" "to" ] value
           | ( "at" "least" | "at" "most" | "above" | "over" | "after" | "below" | "under" | "before" ) value
           | "between" value "and" value
           | ( "one" "of" | "in" ) ( list | parameter | "(" value { "," value } ")" | value { "," value } ) ;

value      = text | number | "true" | "false" | "null" | "nothing" | "date" text | list | object | parameter ;
list       = "[" [ value { "," value } ] "]" ;
object     = "{" [ word ":" value { "," word ":" value } ] "}" ;
parameter  = ":" word ;                                        (* no space after the colon *)
path       = name { "." name } ;
name       = word | "`" characters "`" ;
whole      = a whole number, zero or more, or a parameter holding one ;
```

Limits: 20,000 characters for a query, 32 levels of nesting.
