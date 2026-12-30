-- Which rest refills a named counter. NULL means that only a long rest does.
ALTER TABLE character_resource_pools
    ADD COLUMN reset_on TEXT CHECK (reset_on IN ('short_rest', 'long_rest'));
