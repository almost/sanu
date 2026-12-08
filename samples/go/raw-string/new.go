package store

const query = `
	SELECT id, name, email
	FROM people
	WHERE team = $1`

func load(db *sql.DB, team string) (*sql.Rows, error) {
	return db.Query(query, team)
}
