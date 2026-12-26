package flint

import (
	"fmt"
	"strconv"
)

// Storage keeps small texts under names, also when the server stops: `flint.Storage.Set("round", "3")`.
var Storage storage

type storage struct{}

// Get is what is kept under a name, or false.
func (storage) Get(name string) (string, bool) {
	if kept := StorageGet(name); kept != nil {
		return *kept, true
	}
	return "", false
}

// Number is a number that is kept under a name, or something else if there is none.
func (s storage) Number(name string, otherwise int) int {
	kept, ok := s.Get(name)
	if !ok {
		return otherwise
	}
	n, err := strconv.Atoi(kept)
	if err != nil {
		return otherwise
	}
	return n
}

func (storage) Set(name, value string)             { StorageSet(name, value) }
func (s storage) SetNumber(name string, value int) { s.Set(name, strconv.Itoa(value)) }
func (storage) Delete(name string)                 { StorageDelete(name) }

// Names is the names there are that begin with this.
func (storage) Names(beginning string) []string { return StorageKeys(beginning) }

// DB is the plugin's own SQLite database. Values take the place of the question marks. They can be texts,
// numbers, true and false, bytes or nil:
//
//	flint.DB.Execute("INSERT INTO homes VALUES (?, ?, ?)", player.UUID, "home", x)
//
//	rows, err := flint.DB.Query("SELECT name, x FROM homes WHERE owner = ?", player.UUID)
//	for _, row := range rows {
//		var name string
//		var x float64
//		if err := row.Scan(&name, &x); err != nil { ... }
//	}
var DB database

type database struct{}

// Row is what one row of a query has, one value for each column.
type Row []DbValue

// Execute changes something, and says how many rows it changed.
func (database) Execute(sql string, values ...any) (uint64, error) {
	all, err := dbValues(values)
	if err != nil {
		return 0, err
	}
	return DbExecute(sql, all)
}

// Query asks for something.
func (database) Query(sql string, values ...any) ([]Row, error) {
	all, err := dbValues(values)
	if err != nil {
		return nil, err
	}
	got, err := DbQuery(sql, all)
	rows := make([]Row, len(got.Rows))
	for i, row := range got.Rows {
		rows[i] = row
	}
	return rows, err
}

// Batch runs several statements without values, such as those that make the tables.
func (database) Batch(sql string) error { return DbBatch(sql) }

// LastInsertID is the number SQLite gave the row that was inserted last.
func (database) LastInsertID() int64 { return DbLastInsertID() }

// Transaction does all or nothing: if work gives back an error or panics, nothing of what it did to the
// database stays. (It cannot wait.)
func (d database) Transaction(work func() error) (err error) {
	if err := d.Batch("BEGIN"); err != nil {
		return err
	}
	done := false
	defer func() {
		if !done {
			d.Batch("ROLLBACK")
		}
	}()
	if err := work(); err != nil {
		return err
	}
	if err := d.Batch("COMMIT"); err != nil {
		return err
	}
	done = true
	return nil
}

func dbValues(values []any) ([]DbValue, error) {
	out := make([]DbValue, len(values))
	for i, v := range values {
		switch v := v.(type) {
		case nil:
			out[i] = DbValueNull
		case DbValue:
			out[i] = v
		case string:
			out[i] = DbValueText(v)
		case []byte:
			out[i] = DbValueBlob(v)
		case bool:
			out[i] = DbValueInteger(bit(v))
		case int:
			out[i] = DbValueInteger(v)
		case int32:
			out[i] = DbValueInteger(v)
		case int64:
			out[i] = DbValueInteger(v)
		case uint8:
			out[i] = DbValueInteger(v)
		case uint32:
			out[i] = DbValueInteger(v)
		case uint64:
			out[i] = DbValueInteger(v)
		case float32:
			out[i] = DbValueReal(v)
		case float64:
			out[i] = DbValueReal(v)
		default:
			return nil, fmt.Errorf("the database takes texts, numbers, true and false, bytes and nil, not a %T", v)
		}
	}
	return out, nil
}

// Scan puts the values of a row where these pointers point: to a string, an int, an int32, an int64, a
// float64, a bool, []byte or a DbValue. What is null leaves the variable as it is.
func (r Row) Scan(to ...any) error {
	if len(to) > len(r) {
		return fmt.Errorf("the row has %d values, not %d", len(r), len(to))
	}
	for i, to := range to {
		value := r[i]
		if value == DbValue(DbValueNull) {
			continue
		}
		whole, isWhole := value.(DbValueInteger)
		ok := isWhole
		switch to := to.(type) {
		case *int:
			*to = int(whole)
		case *int32:
			*to = int32(whole)
		case *int64:
			*to = int64(whole)
		case *bool:
			*to = whole != 0
		case *float64:
			if *to = float64(whole); !ok {
				var own DbValueReal
				own, ok = value.(DbValueReal)
				*to = float64(own)
			}
		case *string:
			var own DbValueText
			own, ok = value.(DbValueText)
			*to = string(own)
		case *[]byte:
			var own DbValueBlob
			own, ok = value.(DbValueBlob)
			*to = own
		case *DbValue:
			*to, ok = value, true
		default:
			return fmt.Errorf("a value of the database cannot be put into a %T", to)
		}
		if !ok {
			return fmt.Errorf("column %d is a %T, which does not go into a %T", i+1, value, to)
		}
	}
	return nil
}
