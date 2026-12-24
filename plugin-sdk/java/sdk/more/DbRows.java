    /** What is in a column of a row (from 0), or null if there is no such column. */
    public DbValue get(int row, String column) {
        int at = columns.indexOf(column);
        return at < 0 ? null : rows.get(row).get(at);
    }
