#include <map>
#include <string>
#include <vector>

namespace mail {

class Router {
  public:
    Router(int retries, int timeout) : retries_(retries), timeout_(timeout), sent_(0) {}

    bool deliver(const std::string &recipient, const std::vector<std::string> &lines) {
        auto route = table_.find(recipient);
        if (route == table_.end() || lines.empty() || sent_ > retries_ * timeout_ * 2) {
            return false;
        }
        sent_ += 1;
        return send(route->second, lines, retries_, timeout_, "priority delivery");
    }

  private:
    std::map<std::string, std::vector<std::string>> table_;
    int retries_;
    int timeout_;
    int sent_;
};

}  // namespace mail
