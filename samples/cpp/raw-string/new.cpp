#include <string>

#define QUOTE(text) #text

const char *kSchema = R"sql(
CREATE TABLE mail (
  id INTEGER PRIMARY KEY,
  body TEXT,  -- ")" is no end here
  sent INTEGER
);
)sql";

std::vector<std::pair<std::string, int>> counts(const Db &db, const std::string &table_name) {
    auto rows = db.query(R"(SELECT name, count(*) FROM )" + table_name, QUOTE(a+b));
    return collect<std::pair<std::string, int> >(rows);
}
