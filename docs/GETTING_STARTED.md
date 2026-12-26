# Getting started

This takes about ten minutes. [Install EasyDB](INSTALLATION.md) first.

## 1. Create a database

```sh
mkdir shop && cd shop
easydb init
```

This makes `easydb.json` (settings) and `easydb-data` (your data). It also prints an **admin key**, once. Save it in a password manager.

## 2. Start it

```sh
easydb start
```

Leave this terminal open. `easydb start --background` runs it without one, and `easydb stop` stops it.

## 3. Add something

In a second terminal, in the same folder, run `easydb shell` and type:

```text
add customer with name "Rahul", city "Sirsa" and age 31
add customer with name "Asha", city "Hisar" and age 24
show all customers
```

You did not have to create `customers`: the first `add` did. EasyDB gave each record an `id`.

## 4. Ask questions

```text
show customers where city is "Sirsa"
find customers where age is greater than 25 sorted by name
count customers
```

Text goes in quotes, numbers do not. If something is wrong, EasyDB marks the place:

```text
  show customers where city is Sirsa
                               ^^^^^
Error: Expected a value but found 'Sirsa'
  Put text in quotes: "Sirsa"
```

## 5. Change and delete

```text
update customer where name is "Rahul" set city to "Rohtak"
delete customer where name is "Asha"
```

## 6. Open the dashboard

Go to <http://localhost:8080> and sign in with the admin key. Open `customers`, then double-click a value to edit it.

## 7. Add rules

Without rules, a record can hold anything. In the dashboard, open **Schema** and add a field `email` of type `string`, marked unique. Now EasyDB refuses a second customer with the same email.

## 8. Back up

```sh
easydb backup
```

Copy the file to another machine or drive.

## Next

Connect a website with the [JavaScript SDK](JAVASCRIPT_SDK.md), or run the [examples](../examples/README.md).
