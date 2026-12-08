#pragma once

#include <cstddef>

template <typename Key, typename Value>
class Index
{
public:
    bool insert(const Key &key, const Value &value,
                std::size_t position)
    {
        if (position > size_)
            return false;
        entries_[position] = Entry{key, value};
        return true;
    }

private:
    struct Entry
    {
        Key key;
        Value value;
    };
    Entry *entries_;
    std::size_t size_;
};
