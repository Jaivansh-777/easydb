# Getting started

This takes about ten minutes. [Install EasyDB](INSTALLATION.md) first.

## 1. Create and open a database

```sh
easydb open shop
```

This creates the folder `shop`, starts the database and opens the dashboard in your browser, already signed in. Run the same command whenever you want to open it again. The database keeps running after you close the terminal. To stop it, run `easydb stop` inside `shop`.

On a server without a browser, use `easydb init` and `easydb start`. They give you an admin key to sign in with.

## 2. Make a table by clicking

1. Choose **New table**.
2. Pick a ready-made one such as **Customers**, or choose your own columns.
3. Type into the last line of the table and press Enter. The next line is ready at once.
4. Click a value to change it. **+** at the end of the header adds a column.

The next steps do the same with sentences. In queries and code, a table is called a *collection* and a row a *record*.

## 3. Add something with a sentence

In a terminal, go into the folder with `cd shop`, run `easydb shell` and type:

```text
add customer with name "Rahul", city "Sirsa" and age 31
add customer with name "Asha", city "Hisar" and age 24
show all customers
```

If `customers` does not exist yet, the first `add` creates it. EasyDB gave each record an `id`.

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

## 6. Add rules

Without rules, a record can hold anything. In the dashboard, open **Columns** and add a column `email` of type Text, marked **No duplicates**. Now EasyDB refuses a second customer with the same email.

## 7. Back up

```sh
easydb backup
```

Copy the file to another machine or drive.

## Next

Connect a website with the [JavaScript SDK](JAVASCRIPT_SDK.md), or run the [examples](../examples/README.md).
