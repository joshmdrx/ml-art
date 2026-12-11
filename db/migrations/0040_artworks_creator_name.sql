-- 0040_artworks_creator_name.sql — T-095
--
-- Artist credit for works listed by someone other than the artist.
-- A gallery's page lists many artists' work; `creator_name` names the
-- artist who made each piece ("Isabella Dyson") while `artist_id` stays
-- the page that lists it (the gallery). NULL means the page owner made
-- it, which is every individual artist's page.
--
-- Free text rather than a link to another `artists` row: most artists a
-- gallery shows aren't on Wander. Linking is a later step.
--
-- The search trigger now weights the credit alongside the title, so a
-- search for "Tom Hunter" finds his work on a gallery's page.
--
-- Prod: apply manually via psql BEFORE deploying the api that reads it.

ALTER TABLE artworks
    ADD COLUMN creator_name text
        CHECK (creator_name IS NULL OR char_length(creator_name) BETWEEN 1 AND 200);

CREATE OR REPLACE FUNCTION artworks_search_tsv_refresh() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    NEW.search_tsv :=
        setweight(to_tsvector('english', coalesce(NEW.title, '')), 'A') ||
        setweight(to_tsvector('simple', coalesce(NEW.creator_name, '')), 'A') ||
        setweight(to_tsvector('english', coalesce(NEW.medium, '')), 'B') ||
        setweight(to_tsvector('english', coalesce(NEW.description, '')), 'C');
    RETURN NEW;
END;
$$;

DROP TRIGGER artworks_search_tsv_trg ON artworks;
CREATE TRIGGER artworks_search_tsv_trg
    BEFORE INSERT OR UPDATE OF title, medium, description, creator_name ON artworks
    FOR EACH ROW EXECUTE FUNCTION artworks_search_tsv_refresh();
